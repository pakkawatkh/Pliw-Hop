use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const PROTOCOL_VERSION: u16 = 2;
pub const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024; // 8 MiB

#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("serialization failed: {0}")]
    Encode(#[from] bincode::Error),
    #[error("frame exceeds max size ({0} bytes)")]
    FrameTooLarge(usize),
    #[error("incomplete frame")]
    Incomplete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlatformKind {
    MacOS,
    Windows,
}

impl PlatformKind {
    pub fn current() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::MacOS
        }
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            Self::MacOS
        }
    }
}

/// A single physical display attached to a device in OS virtual desktop coordinates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub id: u32,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    pub fn opposite(self) -> Self {
        match self {
            Edge::Left => Edge::Right,
            Edge::Right => Edge::Left,
            Edge::Top => Edge::Bottom,
            Edge::Bottom => Edge::Top,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Frame {
    Hello {
        device_id: String,
        device_name: String,
        platform: PlatformKind,
        protocol_version: u16,
        screen_width: u32,
        screen_height: u32,
        monitors: Vec<MonitorInfo>,
    },
    PairRequest {
        device_id: String,
        device_name: String,
        pin_hash: String,
    },
    PairResponse {
        accepted: bool,
        reason: Option<String>,
    },
    EnterScreen {
        from_edge: Edge,
        ratio: f32,
    },
    LeaveScreen {
        to_edge: Edge,
        ratio: f32,
    },
    LayoutSync {
        dx: f32,
        dy: f32,
    },
    MouseMoveDelta {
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
    KeyEvent {
        keycode: u32,
        pressed: bool,
        modifiers: Modifiers,
    },
    ClipboardText {
        text: String,
        sha256: String,
    },
    FileOffer {
        transfer_id: String,
        file_name: String,
        total_size: u64,
        sha256: String,
    },
    FileChunk {
        transfer_id: String,
        offset: u64,
        data: Vec<u8>,
    },
    FileAck {
        transfer_id: String,
        accepted: bool,
    },
    Heartbeat {
        timestamp_ms: u64,
    },
}

/// Encodes a frame with a 4-byte big-endian length prefix.
pub fn encode_frame(frame: &Frame) -> Result<Vec<u8>, ProtocolError> {
    let payload = bincode::serialize(frame)?;
    if payload.len() > MAX_FRAME_BYTES {
        return Err(ProtocolError::FrameTooLarge(payload.len()));
    }
    let mut out = Vec::with_capacity(4 + payload.len());
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

/// Decodes a length-prefixed frame from raw bytes.
pub fn decode_frame(buf: &[u8]) -> Result<(Frame, usize), ProtocolError> {
    if buf.len() < 4 {
        return Err(ProtocolError::Incomplete);
    }
    let len = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    if len > MAX_FRAME_BYTES {
        return Err(ProtocolError::FrameTooLarge(len));
    }
    if buf.len() < 4 + len {
        return Err(ProtocolError::Incomplete);
    }
    let frame: Frame = bincode::deserialize(&buf[4..4 + len])?;
    Ok((frame, 4 + len))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_mouse_and_multi_monitor_hello_frames() {
        let frames = vec![
            Frame::Hello {
                device_id: "dev-win".into(),
                device_name: "Windows PC".into(),
                platform: PlatformKind::Windows,
                protocol_version: PROTOCOL_VERSION,
                screen_width: 3840,
                screen_height: 1080,
                monitors: vec![
                    MonitorInfo {
                        id: 1,
                        name: "Display 1".into(),
                        x: 0,
                        y: 0,
                        width: 1920,
                        height: 1080,
                        is_primary: true,
                    },
                    MonitorInfo {
                        id: 2,
                        name: "Display 2".into(),
                        x: 1920,
                        y: 0,
                        width: 1920,
                        height: 1080,
                        is_primary: false,
                    },
                ],
            },
            Frame::EnterScreen {
                from_edge: Edge::Left,
                ratio: 0.42,
            },
            Frame::LayoutSync {
                dx: -1728.0,
                dy: 24.0,
            },
            Frame::MouseMoveDelta { dx: 12.5, dy: -3.25 },
            Frame::KeyEvent {
                keycode: 42,
                pressed: true,
                modifiers: Modifiers {
                    ctrl: true,
                    alt: true,
                    ..Default::default()
                },
            },
        ];

        for frame in frames {
            let encoded = encode_frame(&frame).expect("encode");
            let (decoded, consumed) = decode_frame(&encoded).expect("decode");
            assert_eq!(consumed, encoded.len());
            assert_eq!(decoded, frame);
        }
    }

    #[test]
    fn edge_opposite_is_symmetric() {
        assert_eq!(Edge::Left.opposite(), Edge::Right);
        assert_eq!(Edge::Right.opposite(), Edge::Left);
        assert_eq!(Edge::Top.opposite(), Edge::Bottom);
        assert_eq!(Edge::Bottom.opposite(), Edge::Top);
    }
}
