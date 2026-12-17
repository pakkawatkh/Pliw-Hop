pub mod capture;

use crate::{DisplayRect, PermissionStatus, PlatformBackend, PlatformError};
use core_graphics::display::{CGDisplay, CGMainDisplayID};
use core_graphics::event::{CGEvent, CGEventTapLocation, CGEventType, CGMouseButton};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::CGPoint;
use pliw_hop_protocol::{MouseButton, PlatformKind};
use std::ffi::c_void;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightListenEventAccess() -> bool;
    fn CGWarpMouseCursorPosition(new_cursor_position: CGPoint) -> i32;
    fn CGDisplayHideCursor(display: u32) -> i32;
    fn CGDisplayShowCursor(display: u32) -> i32;
    fn CGEventCreateScrollWheelEvent(
        source: *const c_void,
        units: u32,
        wheel_count: u32,
        wheel1: i32,
        wheel2: i32,
    ) -> *mut c_void;
    fn CGEventPost(tap: u32, event: *mut c_void);
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: *const c_void);
}

pub struct MacOsBackend;

impl MacOsBackend {
    pub fn new() -> Self {
        Self
    }

    fn event_source() -> Result<CGEventSource, PlatformError> {
        CGEventSource::new(CGEventSourceStateID::HIDSystemState)
            .map_err(|_| PlatformError::Api("failed to create CGEventSource".into()))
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

    fn primary_display(&self) -> Result<DisplayRect, PlatformError> {
        let display = CGDisplay::main();
        let bounds = display.bounds();
        Ok(DisplayRect {
            x: bounds.origin.x as f32,
            y: bounds.origin.y as f32,
            width: bounds.size.width as f32,
            height: bounds.size.height as f32,
        })
    }

    fn warp_cursor(&self, x: f32, y: f32) -> Result<(), PlatformError> {
        let point = CGPoint::new(x as f64, y as f64);
        let status = unsafe { CGWarpMouseCursorPosition(point) };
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
        let status = unsafe {
            if visible {
                CGDisplayShowCursor(main_id)
            } else {
                CGDisplayHideCursor(main_id)
            }
        };
        if status == 0 {
            Ok(())
        } else {
            Err(PlatformError::Api(format!(
                "cursor visibility call returned {status}"
            )))
        }
    }

    fn inject_mouse_move(&self, x: f32, y: f32) -> Result<(), PlatformError> {
        let source = Self::event_source()?;
        let point = CGPoint::new(x as f64, y as f64);
        let event = CGEvent::new_mouse_event(
            source,
            CGEventType::MouseMoved,
            point,
            CGMouseButton::Left,
        )
        .map_err(|_| PlatformError::Api("failed to create mouse move event".into()))?;
        event.post(CGEventTapLocation::HID);
        Ok(())
    }

    fn inject_mouse_button(&self, button: MouseButton, pressed: bool) -> Result<(), PlatformError> {
        let source = Self::event_source()?;
        let (event_type, cg_btn) = match (button, pressed) {
            (MouseButton::Left, true) => (CGEventType::LeftMouseDown, CGMouseButton::Left),
            (MouseButton::Left, false) => (CGEventType::LeftMouseUp, CGMouseButton::Left),
            (MouseButton::Right, true) => (CGEventType::RightMouseDown, CGMouseButton::Right),
            (MouseButton::Right, false) => (CGEventType::RightMouseUp, CGMouseButton::Right),
            (_, true) => (CGEventType::OtherMouseDown, CGMouseButton::Center),
            (_, false) => (CGEventType::OtherMouseUp, CGMouseButton::Center),
        };
        let point = CGEvent::new(source.clone())
            .map(|e| e.location())
            .unwrap_or_else(|_| CGPoint::new(0.0, 0.0));
        let event = CGEvent::new_mouse_event(source, event_type, point, cg_btn)
            .map_err(|_| PlatformError::Api("failed to create mouse button event".into()))?;
        event.post(CGEventTapLocation::HID);
        Ok(())
    }

    fn inject_mouse_wheel(&self, dx: f32, dy: f32) -> Result<(), PlatformError> {
        // units = 0 (kCGScrollEventUnitPixel), tap = 0 (kCGHIDEventTap)
        let event = unsafe {
            CGEventCreateScrollWheelEvent(std::ptr::null(), 0, 2, dy as i32, dx as i32)
        };
        if event.is_null() {
            return Err(PlatformError::Api("failed to create scroll event".into()));
        }
        unsafe {
            CGEventPost(0, event);
            CFRelease(event as *const c_void);
        }
        Ok(())
    }

    fn inject_key(&self, keycode: u32, pressed: bool) -> Result<(), PlatformError> {
        let source = Self::event_source()?;
        let event = CGEvent::new_keyboard_event(source, keycode as u16, pressed)
            .map_err(|_| PlatformError::Api("failed to create keyboard event".into()))?;
        event.post(CGEventTapLocation::HID);
        Ok(())
    }
}
