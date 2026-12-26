use pliw_hop_protocol::{Modifiers, MonitorInfo, MouseButton, PlatformKind};
use thiserror::Error;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "windows")]
mod windows;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    #[error("platform API error: {0}")]
    Api(String),
    #[error("clipboard error: {0}")]
    Clipboard(String),
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct DisplayRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PermissionStatus {
    pub platform: PlatformKind,
    pub accessibility_granted: bool,
    pub input_monitoring_granted: bool,
}

#[derive(Debug, Clone)]
pub enum CapturedEvent {
    MouseMove {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    },
    MouseButton {
        button: MouseButton,
        pressed: bool,
    },
    MouseWheel {
        dx: f32,
        dy: f32,
    },
    Key {
        keycode: u32,
        pressed: bool,
        modifiers: Modifiers,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureDecision {
    PassThrough,
    Suppress,
}

pub trait PlatformBackend: Send + Sync {
    fn check_permissions(&self) -> PermissionStatus;
    fn request_permissions(&self) -> PermissionStatus;
    fn primary_display(&self) -> Result<DisplayRect, PlatformError>;
    fn list_displays(&self) -> Result<Vec<MonitorInfo>, PlatformError>;
    fn warp_cursor(&self, x: f32, y: f32) -> Result<(), PlatformError>;
    fn set_cursor_visible(&self, visible: bool) -> Result<(), PlatformError>;
    fn set_cursor_locked(&self, locked: bool) -> Result<(), PlatformError>;
    fn inject_mouse_move(&self, x: f32, y: f32) -> Result<(), PlatformError>;
    fn inject_mouse_button(&self, button: MouseButton, pressed: bool) -> Result<(), PlatformError>;
    fn inject_mouse_wheel(&self, dx: f32, dy: f32) -> Result<(), PlatformError>;
    fn inject_key(&self, keycode: u32, pressed: bool) -> Result<(), PlatformError>;
}

pub fn create_backend() -> Box<dyn PlatformBackend> {
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::MacOsBackend::new())
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsBackend::new())
    }
}

pub fn start_input_capture(
    handler: Box<dyn FnMut(CapturedEvent) -> CaptureDecision + Send>,
) -> Result<(), PlatformError> {
    #[cfg(target_os = "macos")]
    {
        macos::capture::start_macos_capture(handler)
    }
    #[cfg(target_os = "windows")]
    {
        windows::capture::start_windows_capture(handler)
    }
}

pub struct ClipboardBridge;

impl ClipboardBridge {
    pub fn get_text() -> Result<String, PlatformError> {
        let mut cb =
            arboard::Clipboard::new().map_err(|e| PlatformError::Clipboard(e.to_string()))?;
        cb.get_text()
            .map_err(|e| PlatformError::Clipboard(e.to_string()))
    }

    pub fn set_text(text: &str) -> Result<(), PlatformError> {
        let mut cb =
            arboard::Clipboard::new().map_err(|e| PlatformError::Clipboard(e.to_string()))?;
        cb.set_text(text.to_string())
            .map_err(|e| PlatformError::Clipboard(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_reports_valid_displays() {
        let backend = create_backend();
        let perms = backend.check_permissions();
        assert_eq!(perms.platform, PlatformKind::current());
        let display = backend.primary_display().expect("primary display");
        assert!(display.width > 0.0);
        assert!(display.height > 0.0);
        let monitors = backend.list_displays().expect("list displays");
        assert!(!monitors.is_empty());
        assert!(monitors.iter().all(|m| m.width > 0 && m.height > 0));
    }
}
