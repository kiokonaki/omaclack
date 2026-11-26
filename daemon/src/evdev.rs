//! Raw evdev reader: every /dev/input/event* we may open, key press/release,
//! mouse wheel notches (REL_WHEEL / REL_HWHEEL), and 2-finger touchpad scroll
//! (ABS_MT_POSITION_Y with 2 active slots).

use std::collections::{HashMap, HashSet};
use std::os::fd::RawFd;
use std::time::Instant;

const EV_KEY: u16 = 0x01;
const EV_REL: u16 = 0x02;
const EV_ABS: u16 = 0x03;
const REL_HWHEEL: u16 = 0x06;
const REL_WHEEL: u16 = 0x08;
const ABS_MT_SLOT: u16 = 0x2f;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;
const EVIOCGNAME: libc::c_ulong = 0x8100_4506; // _IOC(_IOC_READ, 'E', 0x06, 256)
const EVIOCGABS_MT_Y: libc::c_ulong = 0x8018_4576; // _IOR('E', 0x40 + 0x36, 24)
const EVENT_SIZE: usize = 24; // struct input_event on 64-bit

/// Filtered input events emitted from evdev.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputEvent {
    Key { code: u16, down: bool },
    Scroll { delta: i32 },
}

/// Per-device 2-finger touchpad scroll tracker. Single-finger motion and 3+
/// finger gestures never emit scroll events.
pub struct TouchScroll {
    slot: i32,
    active_slots: HashSet<i32>,
    last_y: Option<i32>,
    accum_y: i32,
    step: i32,
}

impl TouchScroll {
    pub fn new(y_span: i32) -> Self {
        let step = if y_span > 100 { (y_span / 18).max(24) } else { 52 };
        TouchScroll { slot: 0, active_slots: HashSet::new(), last_y: None, accum_y: 0, step }
    }

    pub fn feed_abs(&mut self, code: u16, value: i32) -> Option<i32> {
        match code {
            ABS_MT_SLOT => {
                self.slot = value;
                None
            }
            ABS_MT_TRACKING_ID => {
                if value >= 0 {
                    self.active_slots.insert(self.slot);
                } else {
                    self.active_slots.remove(&self.slot);
                }
                if self.active_slots.len() != 2 {
                    self.last_y = None;
                    self.accum_y = 0;
                }
                None
            }
            ABS_MT_POSITION_Y => {
                if self.active_slots.len() != 2 || self.slot != 0 {
                    return None;
                }
                let prev = match self.last_y {
                    Some(p) => p,
                    None => { self.last_y = Some(value); return None; }
                };
                self.last_y = Some(value);
                let dy = value - prev;
                if dy.abs() > self.step * 6 {
                    // Ignore palm/jump spikes.
                    return None;
                }
                self.accum_y += dy;
                if self.accum_y.abs() >= self.step {
                    let steps = self.accum_y / self.step;
                    self.accum_y -= steps * self.step;
                    // Moving fingers up (negative dy) scrolls content down -> positive notch feels upward.
                    return Some(-steps.signum());
                }
                None
            }
            _ => None,
        }
    }
}

pub struct InputReader {
    fds: HashMap<RawFd, String>,
    names: HashMap<RawFd, String>,
    touch: HashMap<RawFd, TouchScroll>,
    last_scan: Option<Instant>,
    pub denied: bool,
}

impl InputReader {
    pub fn new() -> Self {
        InputReader {
            fds: HashMap::new(), names: HashMap::new(), touch: HashMap::new(),
            last_scan: None, denied: false,
        }
    }

    pub fn fds(&self) -> Vec<RawFd> { self.fds.keys().copied().collect() }
    pub fn name(&self, fd: RawFd) -> String { self.names.get(&fd).cloned().unwrap_or_default() }

    pub fn scan(&mut self) {
        if let Some(t) = self.last_scan {
            if t.elapsed().as_secs_f64() < super::RESCAN_S_PUB { return; }
        }
        self.last_scan = Some(Instant::now());
        let entries = match std::fs::read_dir("/dev/input") { Ok(e) => e, Err(_) => return };
        let open: HashSet<String> = self.fds.values().cloned().collect();
        self.denied = false;
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !name.starts_with("event") { continue; }
            let path = format!("/dev/input/{}", name);
            if open.contains(&path) { continue; }
            let c = std::ffi::CString::new(path.clone()).unwrap();
            let fd = unsafe { libc::open(c.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC) };
            if fd < 0 {
                if std::io::Error::last_os_error().kind() == std::io::ErrorKind::PermissionDenied { self.denied = true; }
                continue;
            }
            self.names.insert(fd, device_name(fd));
            if let Some(span) = mt_y_span(fd) {
                self.touch.insert(fd, TouchScroll::new(span));
            }
            self.fds.insert(fd, path);
        }
        self.denied = self.denied && self.fds.is_empty();
    }

    pub fn read_events(&mut self, fd: RawFd) -> Vec<InputEvent> {
        let mut buf = [0u8; EVENT_SIZE * 64];
        let n = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
        if n < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::WouldBlock { return vec![]; }
            self.close(fd);
            return vec![];
        }
        if n == 0 { self.close(fd); return vec![]; }
        parse_events_with_touch(&buf[..n as usize], self.touch.get_mut(&fd))
    }

    fn close(&mut self, fd: RawFd) {
        self.fds.remove(&fd);
        self.names.remove(&fd);
        self.touch.remove(&fd);
        unsafe { libc::close(fd) };
    }
}

#[cfg(test)]
pub fn parse_events(buf: &[u8]) -> Vec<InputEvent> {
    parse_events_with_touch(buf, None)
}

pub fn parse_events_with_touch(buf: &[u8], mut touch: Option<&mut TouchScroll>) -> Vec<InputEvent> {
    let mut out = Vec::new();
    let mut off = 0usize;
    while off + EVENT_SIZE <= buf.len() {
        let etype = u16::from_ne_bytes([buf[off + 16], buf[off + 17]]);
        let code = u16::from_ne_bytes([buf[off + 18], buf[off + 19]]);
        let value = i32::from_ne_bytes([buf[off + 20], buf[off + 21], buf[off + 22], buf[off + 23]]);
        off += EVENT_SIZE;
        if etype == EV_KEY && (value == 0 || value == 1) {
            if code < super::KEY_MAX_KEYBOARD || (super::BTN_MOUSE_MIN..=super::BTN_MOUSE_MAX).contains(&code) {
                out.push(InputEvent::Key { code, down: value == 1 });
            }
        } else if etype == EV_REL && (code == REL_WHEEL || code == REL_HWHEEL) && value != 0 {
            out.push(InputEvent::Scroll { delta: value });
        } else if etype == EV_ABS {
            if let Some(ts) = touch.as_deref_mut() {
                if let Some(delta) = ts.feed_abs(code, value) {
                    out.push(InputEvent::Scroll { delta });
                }
            }
        }
    }
    out
}

fn device_name(fd: RawFd) -> String {
    let mut buf = [0u8; 256];
    let r = unsafe { libc::ioctl(fd, EVIOCGNAME as _, buf.as_mut_ptr()) };
    if r < 0 { return String::new(); }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).trim().to_string()
}

fn mt_y_span(fd: RawFd) -> Option<i32> {
    let mut abs = [0i32; 6]; // value, min, max, fuzz, flat, res
    let r = unsafe { libc::ioctl(fd, EVIOCGABS_MT_Y as _, abs.as_mut_ptr()) };
    if r < 0 { return None; }
    let span = abs[2] - abs[1];
    if span > 0 { Some(span) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(etype: u16, code: u16, value: i32) -> [u8; EVENT_SIZE] {
        let mut b = [0u8; EVENT_SIZE];
        b[16..18].copy_from_slice(&etype.to_ne_bytes());
        b[18..20].copy_from_slice(&code.to_ne_bytes());
        b[20..24].copy_from_slice(&value.to_ne_bytes());
        b
    }

    #[test]
    fn keeps_key_down_and_up_and_scroll_drops_repeat_and_motion() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&ev(EV_KEY, 30, 1));
        buf.extend_from_slice(&ev(EV_KEY, 30, 0));
        buf.extend_from_slice(&ev(EV_KEY, 30, 2));
        buf.extend_from_slice(&ev(EV_REL, 0, 5));
        buf.extend_from_slice(&ev(EV_REL, REL_WHEEL, -1));
        buf.extend_from_slice(&ev(EV_KEY, 0x110, 1));
        buf.extend_from_slice(&ev(EV_KEY, 0x160, 1));
        buf.extend_from_slice(&ev(0x00, 0, 0));
        assert_eq!(parse_events(&buf), vec![
            InputEvent::Key { code: 30, down: true },
            InputEvent::Key { code: 30, down: false },
            InputEvent::Scroll { delta: -1 },
            InputEvent::Key { code: 0x110, down: true },
        ]);
    }

    #[test]
    fn two_finger_touchpad_scroll_emits_notches_one_finger_silent() {
        let mut ts = TouchScroll::new(900); // step = 50
        let mut buf = Vec::new();
        // One finger only: should NOT emit scroll.
        buf.extend_from_slice(&ev(EV_ABS, ABS_MT_SLOT, 0));
        buf.extend_from_slice(&ev(EV_ABS, ABS_MT_TRACKING_ID, 1));
        buf.extend_from_slice(&ev(EV_ABS, ABS_MT_POSITION_Y, 400));
        buf.extend_from_slice(&ev(EV_ABS, ABS_MT_POSITION_Y, 200));
        assert!(parse_events_with_touch(&buf, Some(&mut ts)).is_empty());

        // Add second finger -> 2-finger glide up by 60 -> emits Scroll { delta: 1 }.
        buf.clear();
        buf.extend_from_slice(&ev(EV_ABS, ABS_MT_SLOT, 1));
        buf.extend_from_slice(&ev(EV_ABS, ABS_MT_TRACKING_ID, 2));
        buf.extend_from_slice(&ev(EV_ABS, ABS_MT_SLOT, 0));
        buf.extend_from_slice(&ev(EV_ABS, ABS_MT_POSITION_Y, 400));
        buf.extend_from_slice(&ev(EV_ABS, ABS_MT_POSITION_Y, 340));
        assert_eq!(parse_events_with_touch(&buf, Some(&mut ts)), vec![InputEvent::Scroll { delta: 1 }]);
    }
}
