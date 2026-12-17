pub mod capture;

use crate::{DisplayRect, PermissionStatus, PlatformBackend, PlatformError};
use pliw_hop_protocol::{MouseButton, PlatformKind};
use std::mem::size_of;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP,
    MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL,
    MOUSEINPUT, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SetCursorPos, ShowCursor, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

pub struct WindowsBackend;

impl WindowsBackend {
    pub fn new() -> Self {
        Self
    }

    fn send_input(input: INPUT) -> Result<(), PlatformError> {
        let sent = unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
        if sent == 1 {
            Ok(())
        } else {
            Err(PlatformError::Api("SendInput failed".into()))
        }
    }
}

impl PlatformBackend for WindowsBackend {
    fn check_permissions(&self) -> PermissionStatus {
        PermissionStatus {
            platform: PlatformKind::Windows,
            accessibility_granted: true,
            input_monitoring_granted: true,
        }
    }

    fn request_permissions(&self) -> PermissionStatus {
        self.check_permissions()
    }

    fn primary_display(&self) -> Result<DisplayRect, PlatformError> {
        let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) } as f32;
        let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) } as f32;
        let vw = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) } as f32;
        let vh = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) } as f32;
        if vw > 0.0 && vh > 0.0 {
            return Ok(DisplayRect {
                x: vx,
                y: vy,
                width: vw,
                height: vh,
            });
        }
        let width = unsafe { GetSystemMetrics(SM_CXSCREEN) } as f32;
        let height = unsafe { GetSystemMetrics(SM_CYSCREEN) } as f32;
        Ok(DisplayRect {
            x: 0.0,
            y: 0.0,
            width,
            height,
        })
    }

    fn warp_cursor(&self, x: f32, y: f32) -> Result<(), PlatformError> {
        unsafe { SetCursorPos(x as i32, y as i32) }
            .map_err(|e| PlatformError::Api(e.to_string()))
    }

    fn set_cursor_visible(&self, visible: bool) -> Result<(), PlatformError> {
        unsafe {
            ShowCursor(visible);
        }
        Ok(())
    }

    fn set_cursor_locked(&self, locked: bool) -> Result<(), PlatformError> {
        self.set_cursor_visible(!locked)
    }

    fn inject_mouse_move(&self, x: f32, y: f32) -> Result<(), PlatformError> {
        self.warp_cursor(x, y)
    }

    fn inject_mouse_button(&self, button: MouseButton, pressed: bool) -> Result<(), PlatformError> {
        let flags = match (button, pressed) {
            (MouseButton::Left, true) => MOUSEEVENTF_LEFTDOWN,
            (MouseButton::Left, false) => MOUSEEVENTF_LEFTUP,
            (MouseButton::Right, true) => MOUSEEVENTF_RIGHTDOWN,
            (MouseButton::Right, false) => MOUSEEVENTF_RIGHTUP,
            (_, true) => MOUSEEVENTF_MIDDLEDOWN,
            (_, false) => MOUSEEVENTF_MIDDLEUP,
        };
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        Self::send_input(input)
    }

    fn inject_mouse_wheel(&self, dx: f32, dy: f32) -> Result<(), PlatformError> {
        if dy.abs() > f32::EPSILON {
            let input = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        mouseData: (dy as i32) as u32,
                        dwFlags: MOUSEEVENTF_WHEEL,
                        ..Default::default()
                    },
                },
            };
            Self::send_input(input)?;
        }
        if dx.abs() > f32::EPSILON {
            let input = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        mouseData: (dx as i32) as u32,
                        dwFlags: MOUSEEVENTF_HWHEEL,
                        ..Default::default()
                    },
                },
            };
            Self::send_input(input)?;
        }
        Ok(())
    }

    fn inject_key(&self, keycode: u32, pressed: bool) -> Result<(), PlatformError> {
        let flags = if pressed {
            Default::default()
        } else {
            KEYEVENTF_KEYUP
        };
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(keycode as u16),
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        Self::send_input(input)
    }
}
