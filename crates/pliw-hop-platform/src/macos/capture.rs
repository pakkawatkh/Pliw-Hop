use crate::{CaptureDecision, CapturedEvent, PlatformError};
use pliw_hop_protocol::{Modifiers, MouseButton};
use std::ffi::c_void;
use std::sync::Mutex;

pub const PLIW_EVENT_TAG: i64 = 0x504C_4957_484F_5031; // "PLIWHOP1"

type CGEventRef = *mut c_void;
type CGEventTapProxy = *mut c_void;
type CFMachPortRef = *mut c_void;
type CFRunLoopSourceRef = *mut c_void;
type CFRunLoopRef = *mut c_void;
type CFStringRef = *const c_void;

#[repr(C)]
#[derive(Copy, Clone)]
struct CGPointFfi {
    x: f64,
    y: f64,
}

type CGEventTapCallBack = extern "C" fn(
    proxy: CGEventTapProxy,
    event_type: u32,
    event: CGEventRef,
    user_info: *mut c_void,
) -> CGEventRef;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: CGEventTapCallBack,
        user_info: *mut c_void,
    ) -> CFMachPortRef;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGEventGetLocation(event: CGEventRef) -> CGPointFfi;
    fn CGEventGetDoubleValueField(event: CGEventRef, field: u32) -> f64;
    fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
    fn CGEventGetFlags(event: CGEventRef) -> u64;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: CFStringRef;
    fn CFMachPortCreateRunLoopSource(
        allocator: *const c_void,
        port: CFMachPortRef,
        order: isize,
    ) -> CFRunLoopSourceRef;
    fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    fn CFRunLoopAddSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFStringRef);
    fn CFRunLoopRun();
}

const K_CG_SESSION_EVENT_TAP: u32 = 1;
const K_CG_HEAD_INSERT_EVENT_TAP: u32 = 0;
const K_CG_EVENT_TAP_OPTION_DEFAULT: u32 = 0;

const K_CG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
const K_CG_EVENT_LEFT_MOUSE_UP: u32 = 2;
const K_CG_EVENT_RIGHT_MOUSE_DOWN: u32 = 3;
const K_CG_EVENT_RIGHT_MOUSE_UP: u32 = 4;
const K_CG_EVENT_MOUSE_MOVED: u32 = 5;
const K_CG_EVENT_LEFT_MOUSE_DRAGGED: u32 = 6;
const K_CG_EVENT_RIGHT_MOUSE_DRAGGED: u32 = 7;
const K_CG_EVENT_KEY_DOWN: u32 = 10;
const K_CG_EVENT_KEY_UP: u32 = 11;
const K_CG_EVENT_FLAGS_CHANGED: u32 = 12;
const K_CG_EVENT_SCROLL_WHEEL: u32 = 22;
const K_CG_EVENT_OTHER_MOUSE_DOWN: u32 = 25;
const K_CG_EVENT_OTHER_MOUSE_UP: u32 = 26;
const K_CG_EVENT_OTHER_MOUSE_DRAGGED: u32 = 27;
const K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFD;
const K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;

const K_CG_MOUSE_EVENT_DELTA_X: u32 = 4;
const K_CG_MOUSE_EVENT_DELTA_Y: u32 = 5;
const K_CG_KEYBOARD_EVENT_KEYCODE: u32 = 9;
const K_CG_EVENT_SOURCE_USER_DATA: u32 = 42;
const K_CG_SCROLL_WHEEL_EVENT_POINT_DELTA_AXIS_1: u32 = 96;
const K_CG_SCROLL_WHEEL_EVENT_POINT_DELTA_AXIS_2: u32 = 97;

const FLAG_SHIFT: u64 = 1 << 17;
const FLAG_CTRL: u64 = 1 << 18;
const FLAG_ALT: u64 = 1 << 19;
const FLAG_META: u64 = 1 << 20;

struct TapContext {
    tap_port: CFMachPortRef,
    handler: Mutex<Box<dyn FnMut(CapturedEvent) -> CaptureDecision + Send>>,
}

unsafe impl Send for TapContext {}
unsafe impl Sync for TapContext {}

extern "C" fn tap_callback(
    _proxy: CGEventTapProxy,
    event_type: u32,
    event: CGEventRef,
    user_info: *mut c_void,
) -> CGEventRef {
    if user_info.is_null() {
        return event;
    }
    let ctx = unsafe { &*(user_info as *const TapContext) };

    if event_type == K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT
        || event_type == K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT
    {
        unsafe { CGEventTapEnable(ctx.tap_port, true) };
        return event;
    }

    if event.is_null() {
        return event;
    }

    // Fast lock-free filter: ignore synthetic events injected by Pliw Hop itself.
    let tag = unsafe { CGEventGetIntegerValueField(event, K_CG_EVENT_SOURCE_USER_DATA) };
    if tag == PLIW_EVENT_TAG {
        return event;
    }

    let captured = match event_type {
        K_CG_EVENT_MOUSE_MOVED
        | K_CG_EVENT_LEFT_MOUSE_DRAGGED
        | K_CG_EVENT_RIGHT_MOUSE_DRAGGED
        | K_CG_EVENT_OTHER_MOUSE_DRAGGED => {
            let loc = unsafe { CGEventGetLocation(event) };
            let dx = unsafe { CGEventGetDoubleValueField(event, K_CG_MOUSE_EVENT_DELTA_X) } as f32;
            let dy = unsafe { CGEventGetDoubleValueField(event, K_CG_MOUSE_EVENT_DELTA_Y) } as f32;
            Some(CapturedEvent::MouseMove {
                x: loc.x as f32,
                y: loc.y as f32,
                dx,
                dy,
            })
        }
        K_CG_EVENT_LEFT_MOUSE_DOWN => Some(CapturedEvent::MouseButton {
            button: MouseButton::Left,
            pressed: true,
        }),
        K_CG_EVENT_LEFT_MOUSE_UP => Some(CapturedEvent::MouseButton {
            button: MouseButton::Left,
            pressed: false,
        }),
        K_CG_EVENT_RIGHT_MOUSE_DOWN => Some(CapturedEvent::MouseButton {
            button: MouseButton::Right,
            pressed: true,
        }),
        K_CG_EVENT_RIGHT_MOUSE_UP => Some(CapturedEvent::MouseButton {
            button: MouseButton::Right,
            pressed: false,
        }),
        K_CG_EVENT_OTHER_MOUSE_DOWN => Some(CapturedEvent::MouseButton {
            button: MouseButton::Middle,
            pressed: true,
        }),
        K_CG_EVENT_OTHER_MOUSE_UP => Some(CapturedEvent::MouseButton {
            button: MouseButton::Middle,
            pressed: false,
        }),
        K_CG_EVENT_SCROLL_WHEEL => {
            let dy = unsafe {
                CGEventGetIntegerValueField(event, K_CG_SCROLL_WHEEL_EVENT_POINT_DELTA_AXIS_1)
            } as f32;
            let dx = unsafe {
                CGEventGetIntegerValueField(event, K_CG_SCROLL_WHEEL_EVENT_POINT_DELTA_AXIS_2)
            } as f32;
            Some(CapturedEvent::MouseWheel { dx, dy })
        }
        K_CG_EVENT_KEY_DOWN | K_CG_EVENT_KEY_UP => {
            let keycode =
                unsafe { CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) } as u32;
            let flags = unsafe { CGEventGetFlags(event) };
            let modifiers = Modifiers {
                shift: (flags & FLAG_SHIFT) != 0,
                ctrl: (flags & FLAG_CTRL) != 0,
                alt: (flags & FLAG_ALT) != 0,
                meta: (flags & FLAG_META) != 0,
            };
            Some(CapturedEvent::Key {
                keycode,
                pressed: event_type == K_CG_EVENT_KEY_DOWN,
                modifiers,
            })
        }
        K_CG_EVENT_FLAGS_CHANGED => {
            let keycode =
                unsafe { CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) } as u32;
            let flags = unsafe { CGEventGetFlags(event) };
            let modifiers = Modifiers {
                shift: (flags & FLAG_SHIFT) != 0,
                ctrl: (flags & FLAG_CTRL) != 0,
                alt: (flags & FLAG_ALT) != 0,
                meta: (flags & FLAG_META) != 0,
            };
            let pressed = match keycode {
                56 | 60 => modifiers.shift,
                59 | 62 => modifiers.ctrl,
                58 | 61 => modifiers.alt,
                55 | 54 => modifiers.meta,
                _ => false,
            };
            Some(CapturedEvent::Key {
                keycode,
                pressed,
                modifiers,
            })
        }
        _ => None,
    };

    if let Some(ev) = captured {
        if let Ok(mut handler) = ctx.handler.lock() {
            if matches!(handler(ev), CaptureDecision::Suppress) {
                return std::ptr::null_mut();
            }
        }
    }

    event
}

pub fn start_macos_capture(
    handler: Box<dyn FnMut(CapturedEvent) -> CaptureDecision + Send>,
) -> Result<(), PlatformError> {
    let (tx, rx) = std::sync::mpsc::channel::<Result<(), PlatformError>>();

    std::thread::spawn(move || {
        let mask: u64 = (1 << K_CG_EVENT_LEFT_MOUSE_DOWN)
            | (1 << K_CG_EVENT_LEFT_MOUSE_UP)
            | (1 << K_CG_EVENT_RIGHT_MOUSE_DOWN)
            | (1 << K_CG_EVENT_RIGHT_MOUSE_UP)
            | (1 << K_CG_EVENT_MOUSE_MOVED)
            | (1 << K_CG_EVENT_LEFT_MOUSE_DRAGGED)
            | (1 << K_CG_EVENT_RIGHT_MOUSE_DRAGGED)
            | (1 << K_CG_EVENT_KEY_DOWN)
            | (1 << K_CG_EVENT_KEY_UP)
            | (1 << K_CG_EVENT_FLAGS_CHANGED)
            | (1 << K_CG_EVENT_SCROLL_WHEEL)
            | (1 << K_CG_EVENT_OTHER_MOUSE_DOWN)
            | (1 << K_CG_EVENT_OTHER_MOUSE_UP)
            | (1 << K_CG_EVENT_OTHER_MOUSE_DRAGGED);

        let ctx = Box::new(TapContext {
            tap_port: std::ptr::null_mut(),
            handler: Mutex::new(handler),
        });
        let ctx_ptr = Box::into_raw(ctx);

        let tap = unsafe {
            CGEventTapCreate(
                K_CG_SESSION_EVENT_TAP,
                K_CG_HEAD_INSERT_EVENT_TAP,
                K_CG_EVENT_TAP_OPTION_DEFAULT,
                mask,
                tap_callback,
                ctx_ptr as *mut c_void,
            )
        };

        if tap.is_null() {
            unsafe { drop(Box::from_raw(ctx_ptr)) };
            let _ = tx.send(Err(PlatformError::PermissionDenied(
                "CGEventTapCreate returned null — grant Accessibility & Input Monitoring permissions"
                    .into(),
            )));
            return;
        }

        unsafe {
            (*ctx_ptr).tap_port = tap;
            let source = CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0);
            let rl = CFRunLoopGetCurrent();
            CFRunLoopAddSource(rl, source, kCFRunLoopCommonModes);
            CGEventTapEnable(tap, true);
        }

        let _ = tx.send(Ok(()));
        unsafe { CFRunLoopRun() };
    });

    rx.recv()
        .unwrap_or_else(|_| Err(PlatformError::Api("capture thread terminated".into())))
}
