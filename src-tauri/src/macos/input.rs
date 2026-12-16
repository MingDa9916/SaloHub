use parking_lot::Mutex;
use std::{collections::BTreeSet, ffi::c_void, ptr};

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    x: f64,
    y: f64,
}

#[repr(C)]
struct Rect {
    origin: Point,
    width: f64,
    height: f64,
}

type Event = *mut c_void;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn CGEventCreate(source: Event) -> Event;
    fn CGEventGetLocation(event: Event) -> Point;
    fn CGEventCreateKeyboardEvent(source: Event, key: u16, down: bool) -> Event;
    fn CGEventCreateMouseEvent(source: Event, kind: u32, position: Point, button: u32) -> Event;
    fn CGEventKeyboardSetUnicodeString(event: Event, length: usize, text: *const u16);
    fn CGEventSetFlags(event: Event, flags: u64);
    fn CGEventPost(location: u32, event: Event);
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGWarpMouseCursorPosition(position: Point) -> i32;
    fn CGMainDisplayID() -> u32;
    fn CGGetActiveDisplayList(limit: u32, displays: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayBounds(display: u32) -> Rect;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(value: *const c_void);
}

const SESSION_TAP: u32 = 1;
const SHIFT: u64 = 1 << 17;
const CONTROL: u64 = 1 << 18;
const OPTION: u64 = 1 << 19;
const COMMAND: u64 = 1 << 20;
static MODIFIERS: Mutex<BTreeSet<u16>> = Mutex::new(BTreeSet::new());
static MOUSE_BUTTONS: Mutex<[bool; 2]> = Mutex::new([false; 2]);

pub(crate) fn check_access() -> Result<(), String> {
    if unsafe { AXIsProcessTrusted() } {
        Ok(())
    } else {
        Err("请在 macOS「隐私与安全性 → 辅助功能」中允许 SaloHUb 控制键盘和鼠标".into())
    }
}

fn modifier(key: u16) -> u64 {
    match key {
        0x10 | 0xa0 | 0xa1 => SHIFT,
        0x11 | 0xa2 | 0xa3 => CONTROL,
        0x12 | 0xa4 | 0xa5 => OPTION,
        0x5b | 0x5c => COMMAND,
        _ => 0,
    }
}

fn keycode(key: u16) -> Option<u16> {
    // Configurations store Windows virtual keys, independent of the injection backend.
    const LETTERS: [u16; 26] = [0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6];
    const DIGITS: [u16; 10] = [29, 18, 19, 20, 21, 23, 22, 26, 28, 25];
    const NUMPAD: [u16; 10] = [82, 83, 84, 85, 86, 87, 88, 89, 91, 92];
    const FUNCTIONS: [u16; 20] = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90];
    Some(match key {
        0x41..=0x5a => LETTERS[(key - 0x41) as usize],
        0x30..=0x39 => DIGITS[(key - 0x30) as usize],
        0x60..=0x69 => NUMPAD[(key - 0x60) as usize],
        0x70..=0x83 => FUNCTIONS[(key - 0x70) as usize],
        0x08 => 51,
        0x09 => 48,
        0x0d => 36,
        0x10d => 76,
        0x10 | 0xa0 => 56,
        0xa1 => 60,
        0x11 | 0xa2 => 59,
        0xa3 => 62,
        0x12 | 0xa4 => 58,
        0xa5 => 61,
        0x14 => 57,
        0x1b => 53,
        0x20 => 49,
        0x21 => 116,
        0x22 => 121,
        0x23 => 119,
        0x24 => 115,
        0x25 => 123,
        0x26 => 126,
        0x27 => 124,
        0x28 => 125,
        0x2e => 117,
        0x5b => 55,
        0x5c => 54,
        0x6a => 67,
        0x6b => 69,
        0x6d => 78,
        0x6e => 65,
        0x6f => 75,
        0xad => 74,
        0xae => 73,
        0xaf => 72,
        0xba => 41,
        0xbb => 24,
        0xbc => 43,
        0xbd => 27,
        0xbe => 47,
        0xbf => 44,
        0xc0 => 50,
        0xdb => 33,
        0xdc => 42,
        0xdd => 30,
        0xde => 39,
        _ => return None,
    })
}

fn post(event: Event) -> bool {
    if event.is_null() {
        return false;
    }
    unsafe {
        CGEventPost(SESSION_TAP, event);
        CFRelease(event);
    }
    true
}

pub(crate) fn key(vk: u16, down: bool) -> bool {
    let Some(code) = keycode(vk) else { return false };
    if check_access().is_err() {
        return false;
    }
    let event = unsafe { CGEventCreateKeyboardEvent(ptr::null_mut(), code, down) };
    if event.is_null() {
        return false;
    }
    let mut held = MODIFIERS.lock();
    let mut flags = unsafe { CGEventSourceFlagsState(1) };
    if modifier(vk) != 0 {
        if down {
            held.insert(vk);
        } else {
            held.remove(&vk);
            flags &= !modifier(vk);
        }
    }
    flags |= held.iter().map(|key| modifier(*key)).fold(0, |a, b| a | b);
    unsafe { CGEventSetFlags(event, flags) };
    post(event)
}

pub(crate) fn chord(keys: &[u16], key_up: bool) -> bool {
    if key_up {
        return keys.iter().rev().fold(true, |ok, vk| key(*vk, false) && ok);
    }
    for (index, vk) in keys.iter().enumerate() {
        if !key(*vk, true) {
            chord(&keys[..index], true);
            return false;
        }
    }
    true
}

pub(crate) fn text(text: &str) -> bool {
    if check_access().is_err() {
        return false;
    }
    for ch in text.chars() {
        let mut encoded = [0u16; 2];
        let encoded = ch.encode_utf16(&mut encoded);
        for down in [true, false] {
            let event = unsafe { CGEventCreateKeyboardEvent(ptr::null_mut(), 0, down) };
            if event.is_null() {
                return false;
            }
            unsafe { CGEventKeyboardSetUnicodeString(event, encoded.len(), encoded.as_ptr()) };
            post(event);
        }
    }
    true
}

fn current_point() -> Point {
    let event = unsafe { CGEventCreate(ptr::null_mut()) };
    if event.is_null() {
        return Point::default();
    }
    let position = unsafe { CGEventGetLocation(event) };
    unsafe { CFRelease(event) };
    position
}

pub(crate) fn cursor() -> (i32, i32) {
    let point = current_point();
    (point.x.round() as i32, point.y.round() as i32)
}

pub(crate) fn move_to((x, y): (i32, i32)) {
    let point = Point { x: x.into(), y: y.into() };
    let held = MOUSE_BUTTONS.lock();
    let drag = if held[0] { Some((6, 0)) } else if held[1] { Some((7, 1)) } else { None };
    if let Some((kind, button)) = drag {
        post(unsafe { CGEventCreateMouseEvent(ptr::null_mut(), kind, point, button) });
    } else {
        unsafe { CGWarpMouseCursorPosition(point) };
    }
}

pub(crate) fn mouse(right: bool, down: bool) -> bool {
    if check_access().is_err() {
        return false;
    }
    let kind = match (right, down) {
        (false, true) => 1,
        (false, false) => 2,
        (true, true) => 3,
        (true, false) => 4,
    };
    let button = u32::from(right);
    let mut held = MOUSE_BUTTONS.lock();
    if post(unsafe { CGEventCreateMouseEvent(ptr::null_mut(), kind, current_point(), button) }) {
        held[button as usize] = down;
        true
    } else {
        false
    }
}

pub(crate) fn bounds() -> crate::bridges::hisense::pointer::Bounds {
    let mut displays = [0; 32];
    let mut count = 0;
    if unsafe { CGGetActiveDisplayList(displays.len() as u32, displays.as_mut_ptr(), &mut count) } != 0 || count == 0 {
        displays[0] = unsafe { CGMainDisplayID() };
        count = 1;
    }
    let mut left = f64::INFINITY;
    let mut top = f64::INFINITY;
    let mut right = f64::NEG_INFINITY;
    let mut bottom = f64::NEG_INFINITY;
    for display in displays.into_iter().take(count as usize) {
        let rect = unsafe { CGDisplayBounds(display) };
        left = left.min(rect.origin.x);
        top = top.min(rect.origin.y);
        right = right.max(rect.origin.x + rect.width);
        bottom = bottom.max(rect.origin.y + rect.height);
    }
    crate::bridges::hisense::pointer::Bounds {
        left, top, width: (right - left).max(1.0), height: (bottom - top).max(1.0),
    }
}
