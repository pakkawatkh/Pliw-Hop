use crate::{CaptureDecision, CapturedEvent, PlatformError};
use pliw_hop_protocol::{Modifiers, MouseButton};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetCursorPos, GetMessageW, SetWindowsHookExW,
    TranslateMessage, HHOOK, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

pub const PLIW_EXTRA_INFO: usize = 0x504C_4957; // "PLIW"

type CaptureHandler = Box<dyn FnMut(CapturedEvent) -> CaptureDecision + Send>;

struct HookState {
    handler: CaptureHandler,
    last_pos: Option<(i32, i32)>,
}

static HOOK_STATE: OnceLock<Mutex<HookState>> = OnceLock::new();

fn current_modifiers() -> Modifiers {
    let down = |vk: i32| unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 };
    Modifiers {
        shift: down(VK_SHIFT.0 as i32),
        ctrl: down(VK_CONTROL.0 as i32),
        alt: down(VK_MENU.0 as i32),
        meta: down(VK_LWIN.0 as i32) || down(VK_RWIN.0 as i32),
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        // Fast lock-free filter: ignore Pliw Hop's own SendInput events and Win32 injected events
        if info.dwExtraInfo == PLIW_EXTRA_INFO || (info.flags & 0x01) != 0 {
            return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
        }
        if let Some(lock) = HOOK_STATE.get() {
            if let Ok(mut state) = lock.lock() {
                let msg = wparam.0 as u32;
                let mut next_pos = None;
                let ev = match msg {
                    WM_MOUSEMOVE => {
                        let x = info.pt.x;
                        let y = info.pt.y;
                        let mut cur = POINT::default();
                        let (dx, dy) = if GetCursorPos(&mut cur).is_ok() {
                            ((x - cur.x) as f32, (y - cur.y) as f32)
                        } else {
                            match state.last_pos {
                                Some((lx, ly)) => ((x - lx) as f32, (y - ly) as f32),
                                None => (0.0, 0.0),
                            }
                        };
                        next_pos = Some((x, y));
                        Some(CapturedEvent::MouseMove {
                            x: x as f32,
                            y: y as f32,
                            dx,
                            dy,
                        })
                    }
                    WM_LBUTTONDOWN => Some(CapturedEvent::MouseButton {
                        button: MouseButton::Left,
                        pressed: true,
                    }),
                    WM_LBUTTONUP => Some(CapturedEvent::MouseButton {
                        button: MouseButton::Left,
                        pressed: false,
                    }),
                    WM_RBUTTONDOWN => Some(CapturedEvent::MouseButton {
                        button: MouseButton::Right,
                        pressed: true,
                    }),
                    WM_RBUTTONUP => Some(CapturedEvent::MouseButton {
                        button: MouseButton::Right,
                        pressed: false,
                    }),
                    WM_MBUTTONDOWN => Some(CapturedEvent::MouseButton {
                        button: MouseButton::Middle,
                        pressed: true,
                    }),
                    WM_MBUTTONUP => Some(CapturedEvent::MouseButton {
                        button: MouseButton::Middle,
                        pressed: false,
                    }),
                    WM_MOUSEWHEEL => {
                        let delta = ((info.mouseData >> 16) as i16) as f32;
                        Some(CapturedEvent::MouseWheel { dx: 0.0, dy: delta })
                    }
                    _ => None,
                };

                if let Some(captured) = ev {
                    if matches!((state.handler)(captured), CaptureDecision::Suppress) {
                        return LRESULT(1);
                    }
                    if let Some(pos) = next_pos {
                        state.last_pos = Some(pos);
                    }
                }
            }
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        // Ignore synthetic/injected keyboard events (Pliw Hop tag or LLKHF_INJECTED = 0x10)
        if info.dwExtraInfo == PLIW_EXTRA_INFO || (info.flags.0 & 0x10) != 0 {
            return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
        }
        if let Some(lock) = HOOK_STATE.get() {
            if let Ok(mut state) = lock.lock() {
                let msg = wparam.0 as u32;
                let pressed = match msg {
                    WM_KEYDOWN | WM_SYSKEYDOWN => Some(true),
                    WM_KEYUP | WM_SYSKEYUP => Some(false),
                    _ => None,
                };
                if let Some(pressed) = pressed {
                    let ev = CapturedEvent::Key {
                        keycode: info.vkCode,
                        pressed,
                        modifiers: current_modifiers(),
                    };
                    if matches!((state.handler)(ev), CaptureDecision::Suppress) {
                        return LRESULT(1);
                    }
                }
            }
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

pub fn start_windows_capture(handler: CaptureHandler) -> Result<(), PlatformError> {
    super::ensure_dpi_aware();
    let _ = HOOK_STATE.set(Mutex::new(HookState {
        handler,
        last_pos: None,
    }));

    let (tx, rx) = std::sync::mpsc::channel::<Result<(), PlatformError>>();

    std::thread::spawn(move || unsafe {
        super::ensure_dpi_aware();
        let mouse_hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0);
        let kb_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0);

        match (mouse_hook, kb_hook) {
            (Ok(_), Ok(_)) => {
                let _ = tx.send(Ok(()));
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            (Err(e), _) | (_, Err(e)) => {
                let _ = tx.send(Err(PlatformError::Api(format!(
                    "SetWindowsHookExW failed: {e}"
                ))));
            }
        }
    });

    rx.recv()
        .unwrap_or_else(|_| Err(PlatformError::Api("Windows hook thread terminated".into())))
}
