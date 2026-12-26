pub mod capture;

use crate::{DisplayRect, PermissionStatus, PlatformBackend, PlatformError};
use capture::PLIW_EXTRA_INFO;
use pliw_hop_protocol::{MonitorInfo, MouseButton, PlatformKind};
use std::mem::size_of;
use std::sync::Once;
use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SetCursorPos, SetProcessDPIAware, SM_CXSCREEN, SM_CXVIRTUALSCREEN,
    SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

#[link(name = "user32")]
extern "system" {
    fn SetProcessDpiAwarenessContext(value: isize) -> i32;
}

const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;
const MONITORINFOF_PRIMARY: u32 = 1;

static DPI_ONCE: Once = Once::new();

pub(crate) fn ensure_dpi_aware() {
    DPI_ONCE.call_once(|| unsafe {
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) == 0 {
            let _ = SetProcessDPIAware();
        }
    });
}

unsafe extern "system" fn enum_monitor_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    if data.0 == 0 {
        return BOOL(0);
    }
    let list = &mut *(data.0 as *mut Vec<MonitorInfo>);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(hmon, &mut info).as_bool() {
        let rc = info.rcMonitor;
        let width = (rc.right - rc.left).max(0) as u32;
        let height = (rc.bottom - rc.top).max(0) as u32;
        if width > 0 && height > 0 {
            let idx = list.len() as u32 + 1;
            list.push(MonitorInfo {
                id: idx,
                name: format!("Display {idx}"),
                x: rc.left,
                y: rc.top,
                width,
                height,
                is_primary: (info.dwFlags & MONITORINFOF_PRIMARY) != 0,
            });
        }
    }
    BOOL(1)
}

pub struct WindowsBackend;

impl WindowsBackend {
    pub fn new() -> Self {
        ensure_dpi_aware();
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

    fn normalize_virtual_coords(x: f32, y: f32) -> (i32, i32) {
        let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) } as f32;
        let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) } as f32;
        let vw = (unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) }).max(2) as f32;
        let vh = (unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) }).max(2) as f32;

        let nx = (((x - vx) * 65535.0) / (vw - 1.0))
            .round()
            .clamp(0.0, 65535.0) as i32;
        let ny = (((y - vy) * 65535.0) / (vh - 1.0))
            .round()
            .clamp(0.0, 65535.0) as i32;
        (nx, ny)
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

    fn list_displays(&self) -> Result<Vec<MonitorInfo>, PlatformError> {
        let mut monitors: Vec<MonitorInfo> = Vec::new();
        let data = LPARAM(&mut monitors as *mut Vec<MonitorInfo> as isize);
        unsafe {
            let _ = EnumDisplayMonitors(HDC::default(), None, Some(enum_monitor_proc), data);
        }
        if monitors.is_empty() {
            let primary = self.primary_display()?;
            monitors.push(MonitorInfo {
                id: 1,
                name: "Display 1".to_string(),
                x: primary.x.round() as i32,
                y: primary.y.round() as i32,
                width: primary.width.round().max(1.0) as u32,
                height: primary.height.round().max(1.0) as u32,
                is_primary: true,
            });
        }
        monitors.sort_by_key(|m| (!m.is_primary, m.x, m.y));
        for (idx, mon) in monitors.iter_mut().enumerate() {
            mon.id = (idx + 1) as u32;
            mon.name = format!("Display {}", idx + 1);
        }
        Ok(monitors)
    }

    fn warp_cursor(&self, x: f32, y: f32) -> Result<(), PlatformError> {
        if self.inject_mouse_move(x, y).is_ok() {
            return Ok(());
        }
        unsafe { SetCursorPos(x.round() as i32, y.round() as i32) }
            .map_err(|e| PlatformError::Api(e.to_string()))
    }

    fn set_cursor_visible(&self, _visible: bool) -> Result<(), PlatformError> {
        // Never call Win32 `ShowCursor` here: it is process-local and reference-counted,
        // which hides the cursor only when hovering over Pliw Hop's own window.
        Ok(())
    }

    fn set_cursor_locked(&self, _locked: bool) -> Result<(), PlatformError> {
        // Remote cursor locking on Windows is enforced globally by `WH_MOUSE_LL`
        // returning `LRESULT(1)` in `windows/capture.rs`.
        Ok(())
    }

    fn inject_mouse_move(&self, x: f32, y: f32) -> Result<(), PlatformError> {
        let (dx, dy) = Self::normalize_virtual_coords(x, y);
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                    dwExtraInfo: PLIW_EXTRA_INFO,
                    ..Default::default()
                },
            },
        };
        Self::send_input(input)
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
                    dwExtraInfo: PLIW_EXTRA_INFO,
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
                        mouseData: (dy.round() as i32) as u32,
                        dwFlags: MOUSEEVENTF_WHEEL,
                        dwExtraInfo: PLIW_EXTRA_INFO,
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
                        mouseData: (dx.round() as i32) as u32,
                        dwFlags: MOUSEEVENTF_HWHEEL,
                        dwExtraInfo: PLIW_EXTRA_INFO,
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
                    dwExtraInfo: PLIW_EXTRA_INFO,
                    ..Default::default()
                },
            },
        };
        Self::send_input(input)
    }
}
