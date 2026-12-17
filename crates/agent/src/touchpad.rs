//! Three-finger tap on a precision touchpad, read straight from the touchpad's HID reports
//! (Raw Input). Windows does not offer an API for gestures, so a tap is recognised here:
//! three fingers down together, no real movement, all lifted within a fraction of a second.
//!
//! Windows runs its own action for the same tap. Set it to "Nothing" in Settings, Bluetooth &
//! devices, Touchpad, Advanced gestures, or the Nonet settings button does it for you.

use std::collections::HashMap;
use std::sync::Mutex;
use windows::Win32::Devices::HumanInterfaceDevice::{
    HidP_GetButtonCaps, HidP_GetCaps, HidP_GetData, HidP_GetValueCaps, HidP_Input, HIDP_BUTTON_CAPS, HIDP_CAPS, HIDP_DATA,
    HIDP_VALUE_CAPS, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM};
use windows::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RIDEV_INPUTSINK, RIDEV_REMOVE, RIDI_PREPARSEDDATA, RID_INPUT, RIM_TYPEHID,
};

const PAGE_DIGITIZER: u16 = 0x0D;
const USAGE_TOUCHPAD: u16 = 0x05;
const USAGE_TIP: u16 = 0x42;
const USAGE_COUNT: u16 = 0x54;
const PAGE_GENERIC: u16 = 0x01;
const USAGE_X: u16 = 0x30;
const USAGE_Y: u16 = 0x31;

/// A tap that lasts longer than this is a rest, not a tap.
const MAX_TAP_MS: u32 = 350;
/// Movement allowed during a tap, as a share of the touchpad size.
const MAX_MOVE_PERCENT: i32 = 5;

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub time: u32,
    /// Contacts in the whole frame (0 on the continuation reports of a frame).
    pub count: u32,
    /// Contacts touching in this report.
    pub tips: u32,
    pub pos: Option<(i32, i32)>,
}

#[derive(Default)]
pub struct TapDetector {
    active: bool,
    start: u32,
    max: u32,
    moved: bool,
    origin: Option<(i32, i32)>,
}

impl TapDetector {
    pub fn reset(&mut self) {
        *self = TapDetector::default();
    }

    /// Feeds one report. Returns true when a three-finger tap has just finished.
    pub fn feed(&mut self, f: Frame, range: (i32, i32)) -> bool {
        if f.count == 0 {
            return false;
        }
        if f.tips == 0 {
            // Everything lifted.
            let tap = self.active && self.max == 3 && !self.moved && f.time.wrapping_sub(self.start) <= MAX_TAP_MS;
            self.reset();
            return tap;
        }
        if !self.active {
            self.active = true;
            self.start = f.time;
            self.max = 0;
            self.moved = false;
            self.origin = None;
        }
        self.max = self.max.max(f.count);
        if f.time.wrapping_sub(self.start) > MAX_TAP_MS {
            self.moved = true;
        }
        // Compare positions only while all fingers are on the pad, because the first
        // contact changes when one finger lifts early.
        if f.tips == f.count && f.count == 3 {
            if let Some(p) = f.pos {
                match self.origin {
                    None => self.origin = Some(p),
                    Some(o) => {
                        if (p.0 - o.0).abs() * 100 > range.0 * MAX_MOVE_PERCENT || (p.1 - o.1).abs() * 100 > range.1 * MAX_MOVE_PERCENT {
                            self.moved = true;
                        }
                    }
                }
            }
        }
        false
    }
}

struct Device {
    prep: Vec<u8>,
    report_len: usize,
    max_data: usize,
    count_idx: Option<u16>,
    tips: Vec<u16>,
    xs: Vec<u16>,
    ys: Vec<u16>,
    range: (i32, i32),
}

struct State {
    devices: HashMap<isize, Option<Device>>,
    tap: TapDetector,
    last_tap: u32,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// Starts or stops listening to the touchpad.
pub fn enable(hwnd: HWND, on: bool) {
    let rid = RAWINPUTDEVICE {
        usUsagePage: PAGE_DIGITIZER,
        usUsage: USAGE_TOUCHPAD,
        dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
        hwndTarget: if on { hwnd } else { HWND::default() },
    };
    let ok = unsafe { RegisterRawInputDevices(&[rid], std::mem::size_of::<RAWINPUTDEVICE>() as u32).is_ok() };
    crate::trace!("touchpad listening={on} registered={ok}");
    let mut g = STATE.lock().unwrap();
    if on {
        if g.is_none() {
            *g = Some(State { devices: HashMap::new(), tap: TapDetector::default(), last_tap: 0 });
        }
    } else {
        *g = None;
    }
}

fn load_device(h: HANDLE) -> Option<Device> {
    unsafe {
        let mut size = 0u32;
        GetRawInputDeviceInfoW(Some(h), RIDI_PREPARSEDDATA, None, &mut size);
        if size == 0 {
            return None;
        }
        let mut prep = vec![0u8; size as usize];
        let n = GetRawInputDeviceInfoW(Some(h), RIDI_PREPARSEDDATA, Some(prep.as_mut_ptr() as *mut _), &mut size);
        if n == u32::MAX {
            return None;
        }
        let pp = PHIDP_PREPARSED_DATA(prep.as_mut_ptr() as isize);
        let mut caps = HIDP_CAPS::default();
        if HidP_GetCaps(pp, &mut caps).0 < 0 {
            return None;
        }

        let mut dev = Device {
            prep: Vec::new(),
            report_len: caps.InputReportByteLength as usize,
            max_data: 0,
            count_idx: None,
            tips: Vec::new(),
            xs: Vec::new(),
            ys: Vec::new(),
            range: (1, 1),
        };

        let mut n = caps.NumberInputValueCaps;
        let mut vcaps = vec![HIDP_VALUE_CAPS::default(); n as usize];
        if n > 0 && HidP_GetValueCaps(HidP_Input, vcaps.as_mut_ptr(), &mut n, pp).0 >= 0 {
            for c in &vcaps[..n as usize] {
                if c.IsRange != 0 {
                    continue;
                }
                let idx = c.Anonymous.NotRange.DataIndex;
                match (c.UsagePage, c.Anonymous.NotRange.Usage) {
                    (PAGE_DIGITIZER, USAGE_COUNT) => dev.count_idx = Some(idx),
                    (PAGE_GENERIC, USAGE_X) => {
                        dev.xs.push(idx);
                        dev.range.0 = dev.range.0.max(c.LogicalMax);
                    }
                    (PAGE_GENERIC, USAGE_Y) => {
                        dev.ys.push(idx);
                        dev.range.1 = dev.range.1.max(c.LogicalMax);
                    }
                    _ => {}
                }
            }
        }
        let mut n = caps.NumberInputButtonCaps;
        let mut bcaps = vec![HIDP_BUTTON_CAPS::default(); n as usize];
        if n > 0 && HidP_GetButtonCaps(HidP_Input, bcaps.as_mut_ptr(), &mut n, pp).0 >= 0 {
            for c in &bcaps[..n as usize] {
                if c.IsRange == 0 && c.UsagePage == PAGE_DIGITIZER && c.Anonymous.NotRange.Usage == USAGE_TIP {
                    dev.tips.push(c.Anonymous.NotRange.DataIndex);
                }
            }
        }
        dev.max_data = caps.NumberInputDataIndices as usize;
        dev.prep = prep;
        crate::trace!(
            "touchpad device: report {} bytes, count={:?}, tips={}, x={}, y={}, range={:?}",
            dev.report_len,
            dev.count_idx,
            dev.tips.len(),
            dev.xs.len(),
            dev.ys.len(),
            dev.range
        );
        // Without a contact count and tip switches this is not a precision touchpad.
        if dev.count_idx.is_none() || dev.tips.is_empty() {
            return None;
        }
        Some(dev)
    }
}

fn parse(dev: &Device, report: &[u8], time: u32) -> Option<Frame> {
    unsafe {
        let pp = PHIDP_PREPARSED_DATA(dev.prep.as_ptr() as isize);
        let mut data = vec![HIDP_DATA::default(); dev.max_data.max(1)];
        let mut len = data.len() as u32;
        let mut buf = report.to_vec();
        if HidP_GetData(HidP_Input, data.as_mut_ptr(), &mut len, pp, &mut buf).0 < 0 {
            return None;
        }
        let mut count = 0u32;
        let mut tips = 0u32;
        let mut on = vec![false; dev.tips.len()];
        let mut xs: HashMap<u16, i32> = HashMap::new();
        for d in &data[..len as usize] {
            if Some(d.DataIndex) == dev.count_idx {
                count = d.Anonymous.RawValue;
            } else if let Some(i) = dev.tips.iter().position(|&t| t == d.DataIndex) {
                if d.Anonymous.On != 0 {
                    tips += 1;
                    on[i] = true;
                }
            } else if dev.xs.contains(&d.DataIndex) || dev.ys.contains(&d.DataIndex) {
                xs.insert(d.DataIndex, d.Anonymous.RawValue as i32);
            }
        }
        let pos = on.iter().position(|&b| b).and_then(|i| {
            let x = *xs.get(dev.xs.get(i)?)?;
            let y = *xs.get(dev.ys.get(i)?)?;
            Some((x, y))
        });
        Some(Frame { time, count, tips, pos })
    }
}

/// Handles one WM_INPUT. Returns true when a three-finger tap was recognised.
pub fn on_input(lparam: LPARAM, now_ms: u32) -> bool {
    let mut guard = STATE.lock().unwrap();
    let Some(st) = guard.as_mut() else { return false };
    unsafe {
        let hri = HRAWINPUT(lparam.0 as *mut _);
        let mut size = 0u32;
        let hdr = std::mem::size_of::<RAWINPUTHEADER>() as u32;
        GetRawInputData(hri, RID_INPUT, None, &mut size, hdr);
        if size == 0 {
            return false;
        }
        // 8-byte aligned buffer for the RAWINPUT structure.
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        if GetRawInputData(hri, RID_INPUT, Some(buf.as_mut_ptr() as *mut _), &mut size, hdr) == u32::MAX {
            return false;
        }
        let ri = &*(buf.as_ptr() as *const RAWINPUT);
        if ri.header.dwType != RIM_TYPEHID.0 {
            return false;
        }
        let key = ri.header.hDevice.0 as isize;
        let dev = st.devices.entry(key).or_insert_with(|| load_device(ri.header.hDevice));
        let Some(dev) = dev.as_ref() else { return false };
        let hid = &ri.data.hid;
        let each = hid.dwSizeHid as usize;
        if each == 0 {
            return false;
        }
        let bytes = std::slice::from_raw_parts(hid.bRawData.as_ptr(), each * hid.dwCount as usize);
        let range = dev.range;
        let mut tapped = false;
        for report in bytes.chunks(each) {
            if let Some(f) = parse(dev, report, now_ms) {
                if st.tap.feed(f, range) {
                    tapped = true;
                }
            }
        }
        if tapped {
            // Ignore a second tap that follows too closely (a double tap on the pad).
            if now_ms.wrapping_sub(st.last_tap) < 600 {
                return false;
            }
            st.last_tap = now_ms;
        }
        tapped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(time: u32, count: u32, tips: u32, pos: (i32, i32)) -> Frame {
        Frame { time, count, tips, pos: Some(pos) }
    }
    const R: (i32, i32) = (1000, 600);

    #[test]
    fn three_finger_tap_is_recognised() {
        let mut d = TapDetector::default();
        assert!(!d.feed(f(0, 1, 1, (100, 100)), R));
        assert!(!d.feed(f(15, 2, 2, (100, 100)), R));
        assert!(!d.feed(f(30, 3, 3, (102, 101)), R));
        assert!(!d.feed(f(90, 3, 2, (900, 100)), R)); // first finger lifts, position jumps
        assert!(d.feed(f(110, 3, 0, (0, 0)), R));
    }

    #[test]
    fn long_rest_is_not_a_tap() {
        let mut d = TapDetector::default();
        d.feed(f(0, 3, 3, (100, 100)), R);
        d.feed(f(200, 3, 3, (100, 100)), R);
        assert!(!d.feed(f(600, 3, 0, (0, 0)), R));
    }

    #[test]
    fn swipe_is_not_a_tap() {
        let mut d = TapDetector::default();
        d.feed(f(0, 3, 3, (100, 100)), R);
        d.feed(f(60, 3, 3, (400, 100)), R);
        assert!(!d.feed(f(120, 3, 0, (0, 0)), R));
    }

    #[test]
    fn two_and_four_fingers_are_not_taps() {
        let mut d = TapDetector::default();
        d.feed(f(0, 2, 2, (100, 100)), R);
        assert!(!d.feed(f(80, 2, 0, (0, 0)), R));
        d.feed(f(0, 4, 4, (100, 100)), R);
        assert!(!d.feed(f(80, 4, 0, (0, 0)), R));
    }

    #[test]
    fn continuation_reports_are_ignored() {
        let mut d = TapDetector::default();
        d.feed(f(0, 3, 3, (100, 100)), R);
        assert!(!d.feed(f(5, 0, 0, (0, 0)), R));
        assert!(d.feed(f(80, 3, 0, (0, 0)), R));
    }
}
