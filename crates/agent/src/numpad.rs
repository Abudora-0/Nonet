//! The numpad launcher state machine. Pure logic: no Win32 calls, so it is unit tested.
//!
//! Hold numpad 0, type 1 to 3 digits (1-9), release 0 to run. A quick tap of 0, or a digit
//! typed within `hold_ms` of pressing 0, replays the keys so normal typing keeps working.

pub const VK_BACK: u32 = 0x08;
pub const VK_ESCAPE: u32 = 0x1B;
pub const VK_NUMPAD0: u32 = 0x60;

pub fn digit_of(vk: u32) -> Option<char> {
    (0x61..=0x69).contains(&vk).then(|| (b'0' + (vk - 0x60) as u8) as char)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    /// 0 is down, still inside the quick-tap window.
    Pending,
    /// Held long enough: keys are swallowed and the pop-up is showing.
    Command,
    /// 0 was already typed as a normal key; ignore its release.
    Replayed,
    /// Esc was pressed in command mode; swallow until 0 is released.
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Keys to inject (vk, is_down).
    Replay(Vec<(u32, bool)>),
    StartTimer,
    StopTimer,
    ShowPopup,
    UpdatePopup,
    HidePopup,
    Run(String),
}

#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub vk: u32,
    pub down: bool,
    /// Event time in ms (KBDLLHOOKSTRUCT.time).
    pub time: u32,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Out {
    pub swallow: bool,
    pub acts: Vec<Act>,
}

impl Out {
    fn pass() -> Self {
        Out::default()
    }
    fn eat() -> Self {
        Out { swallow: true, acts: vec![] }
    }
    fn eat_with(acts: Vec<Act>) -> Self {
        Out { swallow: true, acts }
    }
}

pub struct Numpad {
    pub phase: Phase,
    pub code: String,
    pub hold_ms: u32,
    t0: u32,
}

impl Numpad {
    pub fn new(hold_ms: u32) -> Self {
        Numpad { phase: Phase::Idle, code: String::new(), hold_ms, t0: 0 }
    }

    pub fn is_idle(&self) -> bool {
        self.phase == Phase::Idle
    }

    pub fn reset(&mut self) {
        self.phase = Phase::Idle;
        self.code.clear();
    }

    fn quick(&self, k: Key) -> bool {
        k.time.wrapping_sub(self.t0) < self.hold_ms
    }

    /// `allowed` is only read when 0 goes down (modifiers, full-screen app, paused).
    pub fn on_key(&mut self, k: Key, allowed: bool) -> Out {
        let is0 = k.vk == VK_NUMPAD0;
        let digit = digit_of(k.vk);
        match self.phase {
            Phase::Idle => {
                if is0 && k.down && allowed {
                    self.phase = Phase::Pending;
                    self.t0 = k.time;
                    self.code.clear();
                    Out::eat_with(vec![Act::StartTimer])
                } else {
                    Out::pass()
                }
            }
            Phase::Pending => {
                if is0 {
                    if k.down {
                        return Out::eat();
                    }
                    self.phase = Phase::Idle;
                    let mut acts = vec![Act::StopTimer];
                    if self.quick(k) {
                        acts.push(Act::Replay(vec![(VK_NUMPAD0, true), (VK_NUMPAD0, false)]));
                    }
                    // Held longer with no digits: nothing happens.
                    return Out::eat_with(acts);
                }
                if let (Some(d), true) = (digit, k.down) {
                    if self.quick(k) {
                        self.phase = Phase::Replayed;
                        return Out::eat_with(vec![
                            Act::StopTimer,
                            Act::Replay(vec![(VK_NUMPAD0, true), (VK_NUMPAD0, false), (k.vk, true)]),
                        ]);
                    }
                    self.phase = Phase::Command;
                    self.code.push(d);
                    return Out::eat_with(vec![Act::StopTimer, Act::ShowPopup]);
                }
                Out::pass()
            }
            Phase::Command => {
                if is0 {
                    if k.down {
                        return Out::eat();
                    }
                    self.phase = Phase::Idle;
                    let code = std::mem::take(&mut self.code);
                    let mut acts = vec![Act::HidePopup];
                    if !code.is_empty() {
                        acts.push(Act::Run(code));
                    }
                    return Out::eat_with(acts);
                }
                if let Some(d) = digit {
                    if k.down && self.code.len() < 3 {
                        self.code.push(d);
                        return Out::eat_with(vec![Act::UpdatePopup]);
                    }
                    return Out::eat();
                }
                if k.vk == VK_BACK {
                    if k.down && self.code.pop().is_some() {
                        return Out::eat_with(vec![Act::UpdatePopup]);
                    }
                    return Out::eat();
                }
                if k.vk == VK_ESCAPE {
                    if k.down {
                        self.phase = Phase::Cancelled;
                        self.code.clear();
                        return Out::eat_with(vec![Act::HidePopup]);
                    }
                    return Out::eat();
                }
                Out::pass()
            }
            Phase::Replayed => {
                if is0 {
                    if !k.down {
                        self.phase = Phase::Idle;
                    }
                    return Out::eat();
                }
                Out::pass()
            }
            Phase::Cancelled => {
                if is0 {
                    if !k.down {
                        self.phase = Phase::Idle;
                    }
                    return Out::eat();
                }
                if digit.is_some() || k.vk == VK_BACK || k.vk == VK_ESCAPE {
                    return Out::eat();
                }
                Out::pass()
            }
        }
    }

    /// The hold timer fired while 0 is still down.
    pub fn on_timer(&mut self) -> Vec<Act> {
        if self.phase == Phase::Pending {
            self.phase = Phase::Command;
            return vec![Act::ShowPopup];
        }
        vec![]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(vk: u32, down: bool, t: u32) -> Key {
        Key { vk, down, time: t }
    }
    const D3: u32 = 0x63;
    const D7: u32 = 0x67;
    const D8: u32 = 0x68;

    #[test]
    fn quick_tap_types_zero() {
        let mut n = Numpad::new(150);
        let o = n.on_key(k(VK_NUMPAD0, true, 1000), true);
        assert!(o.swallow);
        let o = n.on_key(k(VK_NUMPAD0, false, 1080), true);
        assert!(o.swallow);
        assert!(o.acts.contains(&Act::Replay(vec![(VK_NUMPAD0, true), (VK_NUMPAD0, false)])));
        assert!(n.is_idle());
    }

    #[test]
    fn zero_then_digit_quickly_types_both() {
        let mut n = Numpad::new(150);
        n.on_key(k(VK_NUMPAD0, true, 1000), true);
        let o = n.on_key(k(D3, true, 1100), true);
        assert!(o.swallow);
        assert!(o.acts.contains(&Act::Replay(vec![(VK_NUMPAD0, true), (VK_NUMPAD0, false), (D3, true)])));
        assert_eq!(n.phase, Phase::Replayed);
        // Digit release passes through, 0 release is swallowed.
        assert!(!n.on_key(k(D3, false, 1130), true).swallow);
        assert!(n.on_key(k(VK_NUMPAD0, false, 1160), true).swallow);
        assert!(n.is_idle());
    }

    #[test]
    fn typing_0300_gives_four_chars() {
        // 0 3 0 0 typed fast, each 0 quick.
        let mut n = Numpad::new(150);
        let mut typed = 0;
        let mut count = |o: &Out| {
            for a in &o.acts {
                if let Act::Replay(v) = a {
                    typed += v.iter().filter(|(_, d)| *d).count();
                }
            }
        };
        count(&n.on_key(k(VK_NUMPAD0, true, 0), true));
        count(&n.on_key(k(D3, true, 60), true)); // replays 0 and 3
        n.on_key(k(D3, false, 90), true);
        n.on_key(k(VK_NUMPAD0, false, 100), true);
        count(&n.on_key(k(VK_NUMPAD0, true, 140), true));
        count(&n.on_key(k(VK_NUMPAD0, false, 200), true)); // quick tap -> 0
        count(&n.on_key(k(VK_NUMPAD0, true, 250), true));
        count(&n.on_key(k(VK_NUMPAD0, false, 300), true)); // quick tap -> 0
        // The first 0 and the 3 are replayed together, then two quick 0 taps: 0, 3, 0, 0.
        assert_eq!(typed, 4);
    }

    #[test]
    fn command_mode_runs_code_on_release() {
        let mut n = Numpad::new(150);
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        assert_eq!(n.on_timer(), vec![Act::ShowPopup]);
        assert!(n.on_key(k(D7, true, 400), true).swallow);
        assert!(n.on_key(k(D7, false, 420), true).swallow);
        assert!(n.on_key(k(D8, true, 500), true).swallow);
        let o = n.on_key(k(VK_NUMPAD0, false, 900), true);
        assert!(o.swallow);
        assert_eq!(o.acts, vec![Act::HidePopup, Act::Run("78".into())]);
        assert!(n.is_idle());
    }

    #[test]
    fn held_without_digits_does_nothing() {
        let mut n = Numpad::new(150);
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        n.on_timer();
        let o = n.on_key(k(VK_NUMPAD0, false, 800), true);
        assert_eq!(o.acts, vec![Act::HidePopup]);
    }

    #[test]
    fn held_without_digits_released_before_timer_does_nothing() {
        let mut n = Numpad::new(150);
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        let o = n.on_key(k(VK_NUMPAD0, false, 400), true);
        assert!(o.swallow);
        assert!(!o.acts.iter().any(|a| matches!(a, Act::Replay(_) | Act::Run(_))));
    }

    #[test]
    fn digit_before_timer_but_after_hold_enters_command() {
        let mut n = Numpad::new(150);
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        let o = n.on_key(k(D7, true, 200), true);
        assert_eq!(n.phase, Phase::Command);
        assert!(o.acts.contains(&Act::ShowPopup));
        assert_eq!(n.code, "7");
    }

    #[test]
    fn backspace_and_escape() {
        let mut n = Numpad::new(150);
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        n.on_timer();
        n.on_key(k(D7, true, 300), true);
        n.on_key(k(D8, true, 350), true);
        assert_eq!(n.code, "78");
        n.on_key(k(VK_BACK, true, 400), true);
        assert_eq!(n.code, "7");
        let o = n.on_key(k(VK_ESCAPE, true, 450), true);
        assert!(o.acts.contains(&Act::HidePopup));
        // Releasing 0 after Esc runs nothing.
        let o = n.on_key(k(VK_NUMPAD0, false, 600), true);
        assert!(o.swallow && o.acts.is_empty());
        assert!(n.is_idle());
    }

    #[test]
    fn max_three_digits() {
        let mut n = Numpad::new(150);
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        n.on_timer();
        for t in 0..5 {
            n.on_key(k(D7, true, 300 + t), true);
        }
        assert_eq!(n.code, "777");
    }

    #[test]
    fn not_allowed_passes_through() {
        let mut n = Numpad::new(150);
        let o = n.on_key(k(VK_NUMPAD0, true, 0), false);
        assert!(!o.swallow);
        assert!(n.is_idle());
    }

    #[test]
    fn other_keys_pass() {
        let mut n = Numpad::new(150);
        assert!(!n.on_key(k(0x41, true, 0), true).swallow);
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        n.on_timer();
        assert!(!n.on_key(k(0x41, true, 400), true).swallow);
    }
}
