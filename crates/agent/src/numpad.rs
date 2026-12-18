//! The numpad launcher state machine. Pure logic: no Win32 calls, so it is unit tested.
//!
//! Two ways to start a code, depending on `Mode`:
//! - hold: hold numpad 0, type 1 to 3 digits (1-9), release 0 to run;
//! - tap: tap 0, then type the digits. The code runs after a short pause, on the third digit,
//!   or on Enter.
//!
//! - direct: no 0 at all. Typing a code on the numpad runs it. Only digits that start a known
//!   code are held back, everything else types normally.
//!
//! A tap of 0 that no digit follows, or a digit typed within `hold_ms` of pressing 0, replays
//! the keys so normal typing keeps working. A 0 typed right after another numpad key is
//! always a normal 0, so numbers like 1005 are left alone.

pub const VK_BACK: u32 = 0x08;
pub const VK_ESCAPE: u32 = 0x1B;
pub const VK_NUMPAD0: u32 = 0x60;
pub const VK_RETURN: u32 = 0x0D;

/// A 0 pressed this soon after another numpad key is part of a number being typed.
/// How long a tapped 0 waits for the first digit. Longer than the pause between digits,
/// because reaching for the first key takes longer than typing the next one.
const ARM_MS: u32 = 1500;
const NUMBER_GUARD_MS: u32 = 800;

/// True while the machine is not idle, so the hook knows to look at every key.
pub static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Hold,
    Tap,
    Either,
    /// No 0: the digits of a code are typed directly.
    Direct,
}

impl Mode {
    pub fn parse(s: &str) -> Mode {
        match s {
            "hold" => Mode::Hold,
            "tap" => Mode::Tap,
            "direct" => Mode::Direct,
            _ => Mode::Either,
        }
    }
    pub fn hold(self) -> bool {
        matches!(self, Mode::Hold | Mode::Either)
    }
    pub fn tap(self) -> bool {
        matches!(self, Mode::Tap | Mode::Either)
    }
    /// Codes are typed after the start (a tap) or directly, so the pop-up says "type a code".
    pub fn typed(self) -> bool {
        self != Mode::Hold
    }
}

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
    /// 0 was tapped and released; waiting a moment for the first digit.
    Armed,
    /// Digits are being typed after a tap (0 is up). A pause runs the code.
    Typing,
    /// 0 was already typed as a normal key; ignore its release.
    Replayed,
    /// Esc was pressed in command mode; swallow until 0 is released.
    Cancelled,
    /// Direct mode: digits held back because they may start a code.
    Direct,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Keys to inject (vk, is_down).
    Replay(Vec<(u32, bool)>),
    /// (Re)start the numpad timer with this many ms.
    StartTimer(u32),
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
    pub mode: Mode,
    /// Pause after a tap or a digit before the code runs.
    pub wait_ms: u32,
    /// The codes that exist, for direct mode.
    pub codes: Vec<String>,
    t0: u32,
    last_num: Option<u32>,
}

impl Numpad {
    pub fn new(hold_ms: u32) -> Self {
        Numpad { phase: Phase::Idle, code: String::new(), hold_ms, mode: Mode::Either, wait_ms: 700, codes: Vec::new(), t0: 0, last_num: None }
    }

    fn typing_number(&self, time: u32) -> bool {
        self.last_num.is_some_and(|t| time.wrapping_sub(t) < NUMBER_GUARD_MS)
    }

    fn finish(&mut self) -> Out {
        self.phase = Phase::Idle;
        let code = std::mem::take(&mut self.code);
        let mut acts = vec![Act::StopTimer, Act::HidePopup];
        if !code.is_empty() {
            acts.push(Act::Run(code));
        }
        Out::eat_with(acts)
    }

    /// True when a numpad key was typed a moment ago, so the next key belongs to a number.
    pub fn typing_recent(&self, time: u32) -> bool {
        self.typing_number(time)
    }

    fn is_code(&self, c: &str) -> bool {
        self.codes.iter().any(|x| x == c)
    }

    fn starts_code(&self, c: &str) -> bool {
        self.codes.iter().any(|x| x.starts_with(c))
    }

    fn longer_code(&self, c: &str) -> bool {
        self.codes.iter().any(|x| x.len() > c.len() && x.starts_with(c))
    }

    /// After a digit in direct mode: run the code if nothing longer can follow, else wait.
    fn direct_step(&mut self) -> Out {
        if self.is_code(&self.code) && !self.longer_code(&self.code) {
            return self.finish();
        }
        let show = if self.code.len() == 1 { Act::ShowPopup } else { Act::UpdatePopup };
        Out::eat_with(vec![show, Act::StartTimer(self.wait_ms)])
    }

    /// The typed digits were not a code after all: type them for real, then `then`.
    fn direct_replay(&mut self, then: Option<(u32, bool)>, time: u32) -> Out {
        let mut keys: Vec<(u32, bool)> = Vec::new();
        for c in self.code.chars() {
            let vk = VK_NUMPAD0 + (c as u32 - '0' as u32);
            keys.push((vk, true));
            keys.push((vk, false));
        }
        keys.extend(then);
        self.phase = Phase::Idle;
        self.code.clear();
        self.last_num = Some(time);
        Out::eat_with(vec![Act::StopTimer, Act::HidePopup, Act::Replay(keys)])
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
                if k.down && (is0 || digit.is_some()) {
                    let typing = self.typing_number(k.time);
                    if let (Some(d), true) = (digit, self.mode == Mode::Direct) {
                        if allowed && !typing && self.starts_code(&d.to_string()) {
                            self.phase = Phase::Direct;
                            self.code.clear();
                            self.code.push(d);
                            return self.direct_step();
                        }
                    }
                    if is0 && allowed && !typing && self.mode != Mode::Direct {
                        self.phase = Phase::Pending;
                        self.t0 = k.time;
                        self.code.clear();
                        return Out::eat_with(vec![Act::StartTimer(self.hold_ms)]);
                    }
                    self.last_num = Some(k.time);
                }
                Out::pass()
            }
            Phase::Pending => {
                if is0 {
                    if k.down {
                        return Out::eat();
                    }
                    if self.mode.tap() {
                        // Whether quick or long, wait for the digits that usually follow.
                        self.phase = Phase::Armed;
                        return Out::eat_with(vec![Act::StartTimer(ARM_MS.max(self.wait_ms))]);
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
                        self.last_num = Some(k.time);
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
                    if self.code.is_empty() && self.mode.tap() {
                        // Held a little long, then let go: keep the pop-up for the digits.
                        self.phase = Phase::Typing;
                        return Out::eat_with(vec![Act::StartTimer(ARM_MS.max(self.wait_ms))]);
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
            Phase::Armed => {
                if let (Some(d), true) = (digit, k.down) {
                    self.phase = Phase::Typing;
                    self.code.push(d);
                    return Out::eat_with(vec![Act::ShowPopup, Act::StartTimer(self.wait_ms)]);
                }
                if !k.down {
                    // Releases of keys pressed earlier, and a stray 0 release.
                    return if is0 { Out::eat() } else { Out::pass() };
                }
                if is0 {
                    // A second 0: the first one was a plain 0.
                    self.phase = Phase::Pending;
                    self.t0 = k.time;
                    return Out::eat_with(vec![
                        Act::Replay(vec![(VK_NUMPAD0, true), (VK_NUMPAD0, false)]),
                        Act::StartTimer(self.hold_ms),
                    ]);
                }
                // Any other key: it was a plain 0 after all. Replay in order.
                self.phase = Phase::Idle;
                let mut keys = vec![(VK_NUMPAD0, true), (VK_NUMPAD0, false)];
                if k.vk == VK_ESCAPE {
                    keys.clear();
                    return Out::eat_with(vec![Act::StopTimer]);
                }
                keys.push((k.vk, true));
                Out::eat_with(vec![Act::StopTimer, Act::Replay(keys)])
            }
            Phase::Typing => {
                if is0 {
                    return Out::eat();
                }
                if let Some(d) = digit {
                    if !k.down {
                        return Out::eat();
                    }
                    if self.code.len() < 3 {
                        self.code.push(d);
                    }
                    if self.code.len() == 3 {
                        return self.finish();
                    }
                    return Out::eat_with(vec![Act::UpdatePopup, Act::StartTimer(self.wait_ms)]);
                }
                if k.vk == VK_BACK {
                    if k.down && self.code.pop().is_some() {
                        return Out::eat_with(vec![Act::UpdatePopup, Act::StartTimer(self.wait_ms)]);
                    }
                    return Out::eat();
                }
                if k.vk == VK_RETURN {
                    return if k.down { self.finish() } else { Out::eat() };
                }
                if k.vk == VK_ESCAPE {
                    if k.down {
                        self.phase = Phase::Idle;
                        self.code.clear();
                        return Out::eat_with(vec![Act::StopTimer, Act::HidePopup]);
                    }
                    return Out::eat();
                }
                if k.down {
                    // Some other key: drop the code and let the key through.
                    self.phase = Phase::Idle;
                    self.code.clear();
                    return Out { swallow: false, acts: vec![Act::StopTimer, Act::HidePopup] };
                }
                Out::pass()
            }
            Phase::Direct => {
                if let Some(d) = digit {
                    if !k.down {
                        return Out::eat();
                    }
                    let mut next = self.code.clone();
                    next.push(d);
                    if self.starts_code(&next) {
                        self.code = next;
                        return self.direct_step();
                    }
                    return self.direct_replay(Some((k.vk, true)), k.time);
                }
                if !k.down {
                    return Out::pass();
                }
                match k.vk {
                    VK_ESCAPE => {
                        self.phase = Phase::Idle;
                        self.code.clear();
                        Out::eat_with(vec![Act::StopTimer, Act::HidePopup])
                    }
                    VK_BACK => {
                        self.code.pop();
                        if self.code.is_empty() {
                            self.phase = Phase::Idle;
                            return Out::eat_with(vec![Act::StopTimer, Act::HidePopup]);
                        }
                        Out::eat_with(vec![Act::UpdatePopup, Act::StartTimer(self.wait_ms)])
                    }
                    VK_RETURN if self.is_code(&self.code) => self.finish(),
                    _ => self.direct_replay(Some((k.vk, true)), k.time),
                }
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
        match self.phase {
            Phase::Pending if self.mode.hold() => {
                self.phase = Phase::Command;
                vec![Act::ShowPopup]
            }
            Phase::Armed => {
                // No digit came: it was a plain 0.
                self.phase = Phase::Idle;
                vec![Act::Replay(vec![(VK_NUMPAD0, true), (VK_NUMPAD0, false)])]
            }
            Phase::Typing => self.finish().acts,
            Phase::Direct => {
                if self.is_code(&self.code) {
                    self.finish().acts
                } else {
                    self.direct_replay(None, 0).acts
                }
            }
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hold_only() -> Numpad {
        let mut n = Numpad::new(150);
        n.mode = Mode::Hold;
        n
    }

    fn either() -> Numpad {
        Numpad::new(150)
    }

    fn k(vk: u32, down: bool, t: u32) -> Key {
        Key { vk, down, time: t }
    }
    const D3: u32 = 0x63;
    const D7: u32 = 0x67;
    const D8: u32 = 0x68;

    #[test]
    fn quick_tap_types_zero() {
        let mut n = hold_only();
        let o = n.on_key(k(VK_NUMPAD0, true, 1000), true);
        assert!(o.swallow);
        let o = n.on_key(k(VK_NUMPAD0, false, 1080), true);
        assert!(o.swallow);
        assert!(o.acts.contains(&Act::Replay(vec![(VK_NUMPAD0, true), (VK_NUMPAD0, false)])));
        assert!(n.is_idle());
    }

    #[test]
    fn zero_then_digit_quickly_types_both() {
        let mut n = hold_only();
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
        // 0 3 0 0 typed fast. The first 0 and the 3 are replayed, the other zeros follow a
        // numpad key closely and pass through untouched.
        let mut n = hold_only();
        let mut typed = 0;
        let mut down = |n: &mut Numpad, key: Key| {
            let o = n.on_key(key, true);
            if !o.swallow {
                typed += 1;
            }
            for a in &o.acts {
                if let Act::Replay(v) = a {
                    typed += v.iter().filter(|(_, d)| *d).count();
                }
            }
        };
        down(&mut n, k(VK_NUMPAD0, true, 0));
        down(&mut n, k(D3, true, 60));
        n.on_key(k(D3, false, 90), true);
        n.on_key(k(VK_NUMPAD0, false, 100), true);
        down(&mut n, k(VK_NUMPAD0, true, 140));
        n.on_key(k(VK_NUMPAD0, false, 200), true);
        down(&mut n, k(VK_NUMPAD0, true, 250));
        n.on_key(k(VK_NUMPAD0, false, 300), true);
        assert_eq!(typed, 4);
    }

    #[test]
    fn command_mode_runs_code_on_release() {
        let mut n = hold_only();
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
        let mut n = hold_only();
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        n.on_timer();
        let o = n.on_key(k(VK_NUMPAD0, false, 800), true);
        assert_eq!(o.acts, vec![Act::HidePopup]);
    }

    #[test]
    fn held_without_digits_released_before_timer_does_nothing() {
        let mut n = hold_only();
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        let o = n.on_key(k(VK_NUMPAD0, false, 400), true);
        assert!(o.swallow);
        assert!(!o.acts.iter().any(|a| matches!(a, Act::Replay(_) | Act::Run(_))));
    }

    #[test]
    fn digit_before_timer_but_after_hold_enters_command() {
        let mut n = hold_only();
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        let o = n.on_key(k(D7, true, 200), true);
        assert_eq!(n.phase, Phase::Command);
        assert!(o.acts.contains(&Act::ShowPopup));
        assert_eq!(n.code, "7");
    }

    #[test]
    fn backspace_and_escape() {
        let mut n = hold_only();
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
        let mut n = hold_only();
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        n.on_timer();
        for t in 0..5 {
            n.on_key(k(D7, true, 300 + t), true);
        }
        assert_eq!(n.code, "777");
    }

    #[test]
    fn not_allowed_passes_through() {
        let mut n = hold_only();
        let o = n.on_key(k(VK_NUMPAD0, true, 0), false);
        assert!(!o.swallow);
        assert!(n.is_idle());
    }

    #[test]
    fn other_keys_pass() {
        let mut n = hold_only();
        assert!(!n.on_key(k(0x41, true, 0), true).swallow);
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        n.on_timer();
        assert!(!n.on_key(k(0x41, true, 400), true).swallow);
    }

    #[test]
    fn tap_then_digits_runs_after_pause() {
        let mut n = either();
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        let o = n.on_key(k(VK_NUMPAD0, false, 90), true);
        assert!(o.swallow);
        assert_eq!(o.acts, vec![Act::StartTimer(1500)]);
        assert_eq!(n.phase, Phase::Armed);
        let o = n.on_key(k(D7, true, 400), true);
        assert!(o.swallow && o.acts.contains(&Act::ShowPopup));
        assert!(n.on_key(k(D7, false, 430), true).swallow);
        n.on_key(k(D8, true, 500), true);
        assert_eq!(n.code, "78");
        let acts = n.on_timer();
        assert_eq!(acts, vec![Act::StopTimer, Act::HidePopup, Act::Run("78".into())]);
        assert!(n.is_idle());
    }

    #[test]
    fn tap_code_runs_at_three_digits() {
        let mut n = either();
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        n.on_key(k(VK_NUMPAD0, false, 80), true);
        n.on_key(k(D7, true, 200), true);
        n.on_key(k(D8, true, 260), true);
        let o = n.on_key(k(D7, true, 320), true);
        assert!(o.acts.contains(&Act::Run("787".into())));
        assert!(n.is_idle());
    }

    #[test]
    fn tap_without_digits_types_zero_after_wait() {
        let mut n = either();
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        n.on_key(k(VK_NUMPAD0, false, 80), true);
        assert_eq!(n.on_timer(), vec![Act::Replay(vec![(VK_NUMPAD0, true), (VK_NUMPAD0, false)])]);
        assert!(n.is_idle());
    }

    #[test]
    fn tap_then_other_key_replays_in_order() {
        let mut n = either();
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        n.on_key(k(VK_NUMPAD0, false, 80), true);
        let o = n.on_key(k(0x41, true, 200), true);
        assert!(o.swallow);
        assert!(o.acts.contains(&Act::Replay(vec![(VK_NUMPAD0, true), (VK_NUMPAD0, false), (0x41, true)])));
        assert!(n.is_idle());
    }

    #[test]
    fn long_press_then_release_waits_for_digits() {
        let mut n = either();
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        n.on_timer();
        assert_eq!(n.phase, Phase::Command);
        let o = n.on_key(k(VK_NUMPAD0, false, 300), true);
        assert!(o.swallow && !o.acts.contains(&Act::HidePopup));
        assert_eq!(n.phase, Phase::Typing);
        n.on_key(k(D7, true, 500), true);
        assert_eq!(n.code, "7");
    }

    #[test]
    fn typing_enter_runs_and_esc_cancels() {
        let mut n = either();
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        n.on_key(k(VK_NUMPAD0, false, 80), true);
        n.on_key(k(D7, true, 200), true);
        let o = n.on_key(k(VK_RETURN, true, 300), true);
        assert!(o.swallow && o.acts.contains(&Act::Run("7".into())));

        n.on_key(k(VK_NUMPAD0, true, 2000), true);
        n.on_key(k(VK_NUMPAD0, false, 2080), true);
        n.on_key(k(D7, true, 2200), true);
        let o = n.on_key(k(VK_ESCAPE, true, 2300), true);
        assert!(o.acts.contains(&Act::HidePopup) && !o.acts.iter().any(|a| matches!(a, Act::Run(_))));
        assert!(n.is_idle());
    }

    #[test]
    fn zero_after_a_numpad_digit_is_a_normal_zero() {
        // Typing 1005: the zeros follow a digit closely.
        let mut n = either();
        assert!(!n.on_key(k(0x61, true, 0), true).swallow);
        assert!(!n.on_key(k(VK_NUMPAD0, true, 150), true).swallow);
        assert!(n.is_idle());
        // A pause later, 0 starts a code again.
        assert!(n.on_key(k(VK_NUMPAD0, true, 3000), true).swallow);
        assert_eq!(n.phase, Phase::Pending);
    }

    #[test]
    fn hold_only_mode_keeps_quick_tap_typing_zero() {
        let mut n = hold_only();
        n.on_key(k(VK_NUMPAD0, true, 0), true);
        let o = n.on_key(k(VK_NUMPAD0, false, 80), true);
        assert!(o.acts.contains(&Act::Replay(vec![(VK_NUMPAD0, true), (VK_NUMPAD0, false)])));
        assert!(n.is_idle());
    }

    fn direct(codes: &[&str]) -> Numpad {
        let mut n = Numpad::new(150);
        n.mode = Mode::Direct;
        n.codes = codes.iter().map(|c| c.to_string()).collect();
        n
    }
    const D1: u32 = 0x61;
    const D2: u32 = 0x62;
    const D5: u32 = 0x65;

    #[test]
    fn direct_unique_code_runs_at_once() {
        let mut n = direct(&["3", "12"]);
        let o = n.on_key(k(D3, true, 0), true);
        assert!(o.swallow);
        assert!(o.acts.contains(&Act::Run("3".into())));
        assert!(n.is_idle());
    }

    #[test]
    fn direct_prefix_waits_then_runs_on_second_digit() {
        let mut n = direct(&["1", "12"]);
        let o = n.on_key(k(D1, true, 0), true);
        assert!(o.swallow && o.acts.contains(&Act::ShowPopup));
        assert_eq!(n.phase, Phase::Direct);
        n.on_key(k(D1, false, 40), true);
        let o = n.on_key(k(D2, true, 120), true);
        assert!(o.acts.contains(&Act::Run("12".into())));
        assert!(n.is_idle());
    }

    #[test]
    fn direct_prefix_runs_shorter_code_after_pause() {
        let mut n = direct(&["1", "12"]);
        n.on_key(k(D1, true, 0), true);
        let acts = n.on_timer();
        assert!(acts.contains(&Act::Run("1".into())));
        assert!(n.is_idle());
    }

    #[test]
    fn direct_unknown_digit_passes_and_guards_number() {
        let mut n = direct(&["12"]);
        let o = n.on_key(k(D5, true, 0), true);
        assert!(!o.swallow);
        // 1 right after another numpad key is part of a number, not a code.
        let o = n.on_key(k(D1, true, 100), true);
        assert!(!o.swallow);
        assert!(n.is_idle());
    }

    #[test]
    fn direct_mismatch_types_the_digits() {
        let mut n = direct(&["12"]);
        n.on_key(k(D1, true, 0), true);
        let o = n.on_key(k(D3, true, 80), true);
        assert!(o.swallow);
        assert!(o.acts.contains(&Act::Replay(vec![(D1, true), (D1, false), (D3, true)])));
        assert!(n.is_idle());
    }

    #[test]
    fn direct_incomplete_code_is_typed_after_pause() {
        let mut n = direct(&["12"]);
        n.on_key(k(D1, true, 0), true);
        let acts = n.on_timer();
        assert!(acts.contains(&Act::Replay(vec![(D1, true), (D1, false)])));
        assert!(n.is_idle());
    }

    #[test]
    fn direct_ignores_zero_as_trigger() {
        let mut n = direct(&["12"]);
        assert!(!n.on_key(k(VK_NUMPAD0, true, 0), true).swallow);
        assert!(n.is_idle());
    }
}
