//! Middle-button trigger for the wheel. Pure logic like `numpad.rs`, so it is unit tested.
//!
//! Hold the middle button for `hold_ms` to open the wheel. A quicker press is replayed so a
//! normal middle click (open link in new tab, close tab) still works.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Pending,
    /// Wheel is open and the button is still down.
    Open,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    StartTimer,
    StopTimer,
    /// Inject a full middle click at the current cursor position.
    ReplayClick,
    OpenWheel,
    ReleaseWheel,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Out {
    pub swallow: bool,
    pub acts: Vec<Act>,
}

pub struct Middle {
    pub phase: Phase,
    pub instant: bool,
}

impl Middle {
    pub fn new(instant: bool) -> Self {
        Middle { phase: Phase::Idle, instant }
    }

    pub fn reset(&mut self) {
        self.phase = Phase::Idle;
    }

    /// `allowed` is read when the button goes down (enabled, not excluded, not full screen).
    pub fn on_button(&mut self, down: bool, allowed: bool) -> Out {
        match (self.phase, down) {
            (Phase::Idle, true) if allowed => {
                if self.instant {
                    self.phase = Phase::Open;
                    Out { swallow: true, acts: vec![Act::OpenWheel] }
                } else {
                    self.phase = Phase::Pending;
                    Out { swallow: true, acts: vec![Act::StartTimer] }
                }
            }
            (Phase::Idle, _) => Out::default(),
            (Phase::Pending, true) | (Phase::Open, true) => Out { swallow: true, acts: vec![] },
            (Phase::Pending, false) => {
                self.phase = Phase::Idle;
                Out { swallow: true, acts: vec![Act::StopTimer, Act::ReplayClick] }
            }
            (Phase::Open, false) => {
                self.phase = Phase::Idle;
                Out { swallow: true, acts: vec![Act::ReleaseWheel] }
            }
        }
    }

    pub fn on_timer(&mut self) -> Vec<Act> {
        if self.phase == Phase::Pending {
            self.phase = Phase::Open;
            return vec![Act::OpenWheel];
        }
        vec![]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_click_passes_through() {
        let mut m = Middle::new(false);
        assert_eq!(m.on_button(true, true).acts, vec![Act::StartTimer]);
        let o = m.on_button(false, true);
        assert!(o.swallow);
        assert_eq!(o.acts, vec![Act::StopTimer, Act::ReplayClick]);
        assert_eq!(m.phase, Phase::Idle);
    }

    #[test]
    fn hold_opens_wheel_and_release_selects() {
        let mut m = Middle::new(false);
        m.on_button(true, true);
        assert_eq!(m.on_timer(), vec![Act::OpenWheel]);
        assert_eq!(m.phase, Phase::Open);
        assert_eq!(m.on_button(false, true).acts, vec![Act::ReleaseWheel]);
        assert_eq!(m.phase, Phase::Idle);
    }

    #[test]
    fn instant_opens_on_press() {
        let mut m = Middle::new(true);
        assert_eq!(m.on_button(true, true).acts, vec![Act::OpenWheel]);
        assert_eq!(m.on_timer(), vec![]);
    }

    #[test]
    fn excluded_app_passes_through() {
        let mut m = Middle::new(false);
        let o = m.on_button(true, false);
        assert!(!o.swallow && o.acts.is_empty());
        assert!(!m.on_button(false, false).swallow);
    }
}
