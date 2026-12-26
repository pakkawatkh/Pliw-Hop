pub mod capture;

use crate::{DisplayRect, PermissionStatus, PlatformBackend, PlatformError};
use capture::PLIW_EVENT_TAG;
use core_graphics::display::{CGDisplay, CGMainDisplayID};
use core_graphics::geometry::CGPoint;
use pliw_hop_protocol::{MonitorInfo, MouseButton, PlatformKind};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::OnceLock;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    static kAXTrustedCheckOptionPrompt: *const c_void;
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> bool;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightListenEventAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
    fn CGWarpMouseCursorPosition(new_cursor_position: CGPoint) -> i32;
    fn CGAssociateMouseAndMouseCursorPosition(connected: bool) -> i32;
    fn CGDisplayHideCursor(display: u32) -> i32;
    fn CGDisplayShowCursor(display: u32) -> i32;
    fn CGEventSourceCreate(state_id: i32) -> *mut c_void;
    fn CGEventSourceSetLocalEventsSuppressionInterval(source: *mut c_void, seconds: f64);
    fn CGEventCreateMouseEvent(
        source: *const c_void,
        mouse_type: u32,
        mouse_cursor_position: CGPoint,
        mouse_button: u32,
    ) -> *mut c_void;
    fn CGEventCreateKeyboardEvent(
        source: *const c_void,
        virtual_key: u16,
        key_down: bool,
    ) -> *mut c_void;
    fn CGEventCreateScrollWheelEvent(
        source: *const c_void,
        units: u32,
        wheel_count: u32,
        wheel1: i32,
        wheel2: i32,
    ) -> *mut c_void;
    fn CGEventSetIntegerValueField(event: *mut c_void, field: u32, value: i64);
    fn CGEventPost(tap: u32, event: *mut c_void);
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFBooleanTrue: *const c_void;
    fn CFDictionaryCreate(
        allocator: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        num_values: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *const c_void;
    fn CFRelease(cf: *const c_void);
}

const K_CG_HID_EVENT_TAP: u32 = 0;
const K_CG_EVENT_SOURCE_STATE_PRIVATE: i32 = -1;
const K_CG_EVENT_SOURCE_STATE_HID_SYSTEM: i32 = 1;
const K_CG_EVENT_SOURCE_USER_DATA: u32 = 42;

const CG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
const CG_EVENT_LEFT_MOUSE_UP: u32 = 2;
const CG_EVENT_RIGHT_MOUSE_DOWN: u32 = 3;
const CG_EVENT_RIGHT_MOUSE_UP: u32 = 4;
const CG_EVENT_MOUSE_MOVED: u32 = 5;
const CG_EVENT_LEFT_MOUSE_DRAGGED: u32 = 6;
const CG_EVENT_RIGHT_MOUSE_DRAGGED: u32 = 7;
const CG_EVENT_OTHER_MOUSE_DOWN: u32 = 25;
const CG_EVENT_OTHER_MOUSE_UP: u32 = 26;
const CG_EVENT_OTHER_MOUSE_DRAGGED: u32 = 27;

const CG_MOUSE_BUTTON_LEFT: u32 = 0;
const CG_MOUSE_BUTTON_RIGHT: u32 = 1;
const CG_MOUSE_BUTTON_CENTER: u32 = 2;

const BTN_MASK_LEFT: u8 = 1 << 0;
const BTN_MASK_RIGHT: u8 = 1 << 1;
const BTN_MASK_MIDDLE: u8 = 1 << 2;

struct SharedSource(*mut c_void);
unsafe impl Send for SharedSource {}
unsafe impl Sync for SharedSource {}

static SHARED_SOURCE: OnceLock<SharedSource> = OnceLock::new();
static CURSOR_HIDDEN: AtomicBool = AtomicBool::new(false);
static PRESSED_BUTTONS: AtomicU8 = AtomicU8::new(0);
static LAST_CURSOR_X: AtomicU32 = AtomicU32::new(0);
static LAST_CURSOR_Y: AtomicU32 = AtomicU32::new(0);

fn shared_event_source() -> *const c_void {
    SHARED_SOURCE
        .get_or_init(|| unsafe {
            // Zero out hardware warp suppression on the HID event source as well
            let hid_src = CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_HID_SYSTEM);
            if !hid_src.is_null() {
                CGEventSourceSetLocalEventsSuppressionInterval(hid_src, 0.0);
                CFRelease(hid_src as *const c_void);
            }
            let private_src = CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_PRIVATE);
            if !private_src.is_null() {
                CGEventSourceSetLocalEventsSuppressionInterval(private_src, 0.0);
            }
            SharedSource(private_src)
        })
        .0 as *const c_void
}

fn record_cursor_pos(x: f32, y: f32) {
    LAST_CURSOR_X.store(x.to_bits(), Ordering::Relaxed);
    LAST_CURSOR_Y.store(y.to_bits(), Ordering::Relaxed);
}

fn current_cursor_point() -> CGPoint {
    let x = f32::from_bits(LAST_CURSOR_X.load(Ordering::Relaxed));
    let y = f32::from_bits(LAST_CURSOR_Y.load(Ordering::Relaxed));
    CGPoint::new(f64::from(x), f64::from(y))
}

unsafe fn post_tagged_event(event: *mut c_void) -> Result<(), PlatformError> {
    if event.is_null() {
        return Err(PlatformError::Api("failed to create CGEvent".into()));
    }
    CGEventSetIntegerValueField(event, K_CG_EVENT_SOURCE_USER_DATA, PLIW_EVENT_TAG);
    CGEventPost(K_CG_HID_EVENT_TAP, event);
    CFRelease(event as *const c_void);
    Ok(())
}

pub struct MacOsBackend;

impl MacOsBackend {
    pub fn new() -> Self {
        let _ = shared_event_source();
        Self
    }
}

impl PlatformBackend for MacOsBackend {
    fn check_permissions(&self) -> PermissionStatus {
        let accessibility_granted = unsafe { AXIsProcessTrusted() };
        let input_monitoring_granted = unsafe { CGPreflightListenEventAccess() };
        PermissionStatus {
            platform: PlatformKind::MacOS,
            accessibility_granted,
            input_monitoring_granted,
        }
    }

    fn request_permissions(&self) -> PermissionStatus {
        let accessibility_granted = unsafe {
            let keys = [kAXTrustedCheckOptionPrompt];
            let values = [kCFBooleanTrue];
            let dict = CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                1,
                std::ptr::null(),
                std::ptr::null(),
            );
            let ok = AXIsProcessTrustedWithOptions(dict);
            if !dict.is_null() {
                CFRelease(dict);
            }
            ok
        };
        let input_monitoring_granted = unsafe {
            if CGPreflightListenEventAccess() {
                true
            } else {
                CGRequestListenEventAccess()
            }
        };
        PermissionStatus {
            platform: PlatformKind::MacOS,
            accessibility_granted,
            input_monitoring_granted,
        }
    }

    fn primary_display(&self) -> Result<DisplayRect, PlatformError> {
        if let Ok(ids) = CGDisplay::active_displays() {
            if !ids.is_empty() {
                let mut min_x = f64::INFINITY;
                let mut min_y = f64::INFINITY;
                let mut max_x = f64::NEG_INFINITY;
                let mut max_y = f64::NEG_INFINITY;
                for id in ids {
                    let b = CGDisplay::new(id).bounds();
                    min_x = min_x.min(b.origin.x);
                    min_y = min_y.min(b.origin.y);
                    max_x = max_x.max(b.origin.x + b.size.width);
                    max_y = max_y.max(b.origin.y + b.size.height);
                }
                if max_x > min_x && max_y > min_y {
                    return Ok(DisplayRect {
                        x: min_x as f32,
                        y: min_y as f32,
                        width: (max_x - min_x) as f32,
                        height: (max_y - min_y) as f32,
                    });
                }
            }
        }
        let display = CGDisplay::main();
        let bounds = display.bounds();
        Ok(DisplayRect {
            x: bounds.origin.x as f32,
            y: bounds.origin.y as f32,
            width: bounds.size.width as f32,
            height: bounds.size.height as f32,
        })
    }

    fn list_displays(&self) -> Result<Vec<MonitorInfo>, PlatformError> {
        let main_id = unsafe { CGMainDisplayID() };
        let mut monitors = Vec::new();
        if let Ok(ids) = CGDisplay::active_displays() {
            for (idx, id) in ids.into_iter().enumerate() {
                let b = CGDisplay::new(id).bounds();
                if b.size.width > 0.0 && b.size.height > 0.0 {
                    monitors.push(MonitorInfo {
                        id,
                        name: format!("Display {}", idx + 1),
                        x: b.origin.x.round() as i32,
                        y: b.origin.y.round() as i32,
                        width: b.size.width.round() as u32,
                        height: b.size.height.round() as u32,
                        is_primary: id == main_id,
                    });
                }
            }
        }
        if monitors.is_empty() {
            let b = CGDisplay::main().bounds();
            monitors.push(MonitorInfo {
                id: main_id,
                name: "Display 1".to_string(),
                x: b.origin.x.round() as i32,
                y: b.origin.y.round() as i32,
                width: b.size.width.round().max(1.0) as u32,
                height: b.size.height.round().max(1.0) as u32,
                is_primary: true,
            });
        }
        monitors.sort_by_key(|m| (!m.is_primary, m.x, m.y));
        for (idx, mon) in monitors.iter_mut().enumerate() {
            mon.name = format!("Display {}", idx + 1);
        }
        Ok(monitors)
    }

    fn warp_cursor(&self, x: f32, y: f32) -> Result<(), PlatformError> {
        let _ = shared_event_source();
        record_cursor_pos(x, y);
        let point = CGPoint::new(f64::from(x), f64::from(y));
        let status = unsafe {
            let rc = CGWarpMouseCursorPosition(point);
            // Re-associating immediately clears WindowServer's 250ms post-warp freeze.
            CGAssociateMouseAndMouseCursorPosition(true);
            rc
        };
        if status == 0 {
            Ok(())
        } else {
            Err(PlatformError::Api(format!(
                "CGWarpMouseCursorPosition returned {status}"
            )))
        }
    }

    fn set_cursor_visible(&self, visible: bool) -> Result<(), PlatformError> {
        let main_id = unsafe { CGMainDisplayID() };
        if visible {
            if CURSOR_HIDDEN.swap(false, Ordering::SeqCst) {
                unsafe {
                    CGDisplayShowCursor(main_id);
                }
            }
        } else if !CURSOR_HIDDEN.swap(true, Ordering::SeqCst) {
            unsafe {
                CGDisplayHideCursor(main_id);
            }
        }
        Ok(())
    }

    fn set_cursor_locked(&self, locked: bool) -> Result<(), PlatformError> {
        unsafe {
            CGAssociateMouseAndMouseCursorPosition(!locked);
        }
        let _ = self.set_cursor_visible(!locked);
        Ok(())
    }

    fn inject_mouse_move(&self, x: f32, y: f32) -> Result<(), PlatformError> {
        record_cursor_pos(x, y);
        let point = CGPoint::new(f64::from(x), f64::from(y));
        let mask = PRESSED_BUTTONS.load(Ordering::Relaxed);
        let (event_type, cg_btn) = if (mask & BTN_MASK_LEFT) != 0 {
            (CG_EVENT_LEFT_MOUSE_DRAGGED, CG_MOUSE_BUTTON_LEFT)
        } else if (mask & BTN_MASK_RIGHT) != 0 {
            (CG_EVENT_RIGHT_MOUSE_DRAGGED, CG_MOUSE_BUTTON_RIGHT)
        } else if (mask & BTN_MASK_MIDDLE) != 0 {
            (CG_EVENT_OTHER_MOUSE_DRAGGED, CG_MOUSE_BUTTON_CENTER)
        } else {
            (CG_EVENT_MOUSE_MOVED, CG_MOUSE_BUTTON_LEFT)
        };
        unsafe {
            let ev = CGEventCreateMouseEvent(shared_event_source(), event_type, point, cg_btn);
            post_tagged_event(ev)
        }
    }

    fn inject_mouse_button(&self, button: MouseButton, pressed: bool) -> Result<(), PlatformError> {
        let (bit, event_type, cg_btn) = match (button, pressed) {
            (MouseButton::Left, true) => {
                (BTN_MASK_LEFT, CG_EVENT_LEFT_MOUSE_DOWN, CG_MOUSE_BUTTON_LEFT)
            }
            (MouseButton::Left, false) => {
                (BTN_MASK_LEFT, CG_EVENT_LEFT_MOUSE_UP, CG_MOUSE_BUTTON_LEFT)
            }
            (MouseButton::Right, true) => (
                BTN_MASK_RIGHT,
                CG_EVENT_RIGHT_MOUSE_DOWN,
                CG_MOUSE_BUTTON_RIGHT,
            ),
            (MouseButton::Right, false) => (
                BTN_MASK_RIGHT,
                CG_EVENT_RIGHT_MOUSE_UP,
                CG_MOUSE_BUTTON_RIGHT,
            ),
            (_, true) => (
                BTN_MASK_MIDDLE,
                CG_EVENT_OTHER_MOUSE_DOWN,
                CG_MOUSE_BUTTON_CENTER,
            ),
            (_, false) => (
                BTN_MASK_MIDDLE,
                CG_EVENT_OTHER_MOUSE_UP,
                CG_MOUSE_BUTTON_CENTER,
            ),
        };
        if pressed {
            PRESSED_BUTTONS.fetch_or(bit, Ordering::Relaxed);
        } else {
            PRESSED_BUTTONS.fetch_and(!bit, Ordering::Relaxed);
        }
        let point = current_cursor_point();
        unsafe {
            let ev = CGEventCreateMouseEvent(shared_event_source(), event_type, point, cg_btn);
            post_tagged_event(ev)
        }
    }

    fn inject_mouse_wheel(&self, dx: f32, dy: f32) -> Result<(), PlatformError> {
        unsafe {
            let ev = CGEventCreateScrollWheelEvent(
                shared_event_source(),
                0,
                2,
                dy.round() as i32,
                dx.round() as i32,
            );
            post_tagged_event(ev)
        }
    }

    fn inject_key(&self, keycode: u32, pressed: bool) -> Result<(), PlatformError> {
        unsafe {
            let ev = CGEventCreateKeyboardEvent(shared_event_source(), keycode as u16, pressed);
            post_tagged_event(ev)
        }
    }
}
