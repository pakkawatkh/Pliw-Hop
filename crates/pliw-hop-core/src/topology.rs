use pliw_hop_protocol::{Edge, Modifiers, PlatformKind};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

pub const HEARTBEAT_TIMEOUT: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct ScreenBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl ScreenBounds {
    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn clamp_point(&self, x: f32, y: f32) -> (f32, f32) {
        (
            x.clamp(self.x, self.x + self.width - 1.0),
            y.clamp(self.y, self.y + self.height - 1.0),
        )
    }

    pub fn entry_point(&self, from_edge: Edge, ratio: f32) -> (f32, f32) {
        let r = ratio.clamp(0.0, 1.0);
        let inset = 16.0;
        match from_edge {
            Edge::Left => (self.x + inset, self.y + r * (self.height - 1.0)),
            Edge::Right => (self.x + self.width - inset - 1.0, self.y + r * (self.height - 1.0)),
            Edge::Top => (self.x + r * (self.width - 1.0), self.y + inset),
            Edge::Bottom => (self.x + r * (self.width - 1.0), self.y + self.height - inset - 1.0),
        }
    }
}

/// A display positioned freely in 2D virtual desktop coordinates (in real display units).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ScreenNode {
    pub device_id: String,
    pub device_name: String,
    pub platform: PlatformKind,
    pub is_local: bool,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl ScreenNode {
    pub fn bounds(&self) -> ScreenBounds {
        ScreenBounds {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }
}

/// Snaps `moving` so its closest side sits flush against `anchor` while keeping freeform offset
/// along the shared axis (allowing corner/offset placement without leaving an uncrossable gap).
pub fn snap_to_anchor(moving: &ScreenBounds, anchor: &ScreenBounds) -> (f32, f32) {
    // Candidate snapped positions on all 4 sides of `anchor`, clamped so at least 20% overlaps
    let min_overlap_y = (moving.height.min(anchor.height) * 0.2).max(40.0);
    let min_overlap_x = (moving.width.min(anchor.width) * 0.2).max(40.0);

    let clamped_y = moving
        .y
        .clamp(anchor.y - moving.height + min_overlap_y, anchor.bottom() - min_overlap_y);
    let clamped_x = moving
        .x
        .clamp(anchor.x - moving.width + min_overlap_x, anchor.right() - min_overlap_x);

    let candidates = [
        (anchor.right(), clamped_y),                 // Right of anchor
        (anchor.x - moving.width, clamped_y),        // Left of anchor
        (clamped_x, anchor.bottom()),                // Below anchor
        (clamped_x, anchor.y - moving.height),       // Above anchor
    ];

    let mut best = candidates[0];
    let mut best_dist = f32::INFINITY;
    for (cx, cy) in candidates {
        let dx = cx - moving.x;
        let dy = cy - moving.y;
        let dist = dx * dx + dy * dy;
        if dist < best_dist {
            best_dist = dist;
            best = (cx, cy);
        }
    }
    (best.0.round(), best.1.round())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlOwner {
    Local,
    Remote { peer_id: String, entered_via: Edge },
}

#[derive(Debug, Clone, PartialEq)]
pub enum EdgeAction {
    None,
    SwitchToRemote {
        peer_id: String,
        remote_entry_edge: Edge,
        ratio: f32,
    },
    ReturnToLocal {
        reason: &'static str,
    },
}

pub struct EdgeStateMachine {
    local_bounds: ScreenBounds,
    remote_nodes: Vec<ScreenNode>,
    owner: ControlOwner,
    last_heartbeat: Instant,
    edge_threshold_px: f32,
    adjacency_tolerance_px: f32,
}

impl EdgeStateMachine {
    pub fn new(local_bounds: ScreenBounds) -> Self {
        Self {
            local_bounds,
            remote_nodes: Vec::new(),
            owner: ControlOwner::Local,
            last_heartbeat: Instant::now(),
            edge_threshold_px: 2.5,
            adjacency_tolerance_px: 6.0,
        }
    }

    pub fn force_remote(&mut self, peer_id: String, entered_via: Edge) {
        self.owner = ControlOwner::Remote {
            peer_id,
            entered_via,
        };
        self.last_heartbeat = Instant::now();
    }

    pub fn set_local_bounds(&mut self, bounds: ScreenBounds) {
        self.local_bounds = bounds;
    }

    pub fn set_remote_nodes(&mut self, nodes: Vec<ScreenNode>) {
        self.remote_nodes = nodes.into_iter().filter(|n| !n.is_local).collect();
    }

    pub fn owner(&self) -> &ControlOwner {
        &self.owner
    }

    pub fn record_heartbeat(&mut self) {
        self.last_heartbeat = Instant::now();
    }

    /// Evaluates cursor position in local screen coordinates against all positioned remote screens.
    pub fn on_local_cursor(&mut self, x: f32, y: f32) -> EdgeAction {
        if !matches!(self.owner, ControlOwner::Local) {
            return EdgeAction::None;
        }

        let lb = self.local_bounds;
        let tol = self.adjacency_tolerance_px;

        let edge = if x <= lb.x + self.edge_threshold_px {
            Some(Edge::Left)
        } else if x >= lb.right() - 1.0 - self.edge_threshold_px {
            Some(Edge::Right)
        } else if y <= lb.y + self.edge_threshold_px {
            Some(Edge::Top)
        } else if y >= lb.bottom() - 1.0 - self.edge_threshold_px {
            Some(Edge::Bottom)
        } else {
            None
        };

        let Some(edge) = edge else {
            return EdgeAction::None;
        };

        for node in &self.remote_nodes {
            let rb = node.bounds();
            let matched_ratio = match edge {
                Edge::Right => {
                    if (rb.x - lb.right()).abs() <= tol && y >= rb.y && y <= rb.bottom() {
                        Some(((y - rb.y) / rb.height).clamp(0.0, 1.0))
                    } else {
                        None
                    }
                }
                Edge::Left => {
                    if (rb.right() - lb.x).abs() <= tol && y >= rb.y && y <= rb.bottom() {
                        Some(((y - rb.y) / rb.height).clamp(0.0, 1.0))
                    } else {
                        None
                    }
                }
                Edge::Bottom => {
                    if (rb.y - lb.bottom()).abs() <= tol && x >= rb.x && x <= rb.right() {
                        Some(((x - rb.x) / rb.width).clamp(0.0, 1.0))
                    } else {
                        None
                    }
                }
                Edge::Top => {
                    if (rb.bottom() - lb.y).abs() <= tol && x >= rb.x && x <= rb.right() {
                        Some(((x - rb.x) / rb.width).clamp(0.0, 1.0))
                    } else {
                        None
                    }
                }
            };

            if let Some(ratio) = matched_ratio {
                self.owner = ControlOwner::Remote {
                    peer_id: node.device_id.clone(),
                    entered_via: edge,
                };
                self.last_heartbeat = Instant::now();
                return EdgeAction::SwitchToRemote {
                    peer_id: node.device_id.clone(),
                    remote_entry_edge: edge.opposite(),
                    ratio,
                };
            }
        }

        EdgeAction::None
    }

    /// Emergency escape hotkey: Ctrl + Alt + Esc.
    pub fn on_key_check_escape(&mut self, is_escape_key: bool, modifiers: Modifiers) -> EdgeAction {
        if matches!(self.owner, ControlOwner::Remote { .. })
            && is_escape_key
            && modifiers.ctrl
            && modifiers.alt
        {
            self.owner = ControlOwner::Local;
            return EdgeAction::ReturnToLocal {
                reason: "emergency_hotkey",
            };
        }
        EdgeAction::None
    }

    pub fn check_timeout(&mut self, now: Instant) -> EdgeAction {
        if matches!(self.owner, ControlOwner::Remote { .. })
            && now.duration_since(self.last_heartbeat) > HEARTBEAT_TIMEOUT
        {
            self.owner = ControlOwner::Local;
            return EdgeAction::ReturnToLocal {
                reason: "heartbeat_timeout",
            };
        }
        EdgeAction::None
    }

    pub fn return_to_local(&mut self) {
        self.owner = ControlOwner::Local;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_screen_only_switches_within_shared_overlap() {
        // Local Mac: 1728x1117 at (0, 0)
        // Remote Windows PC: 2560x1440 placed on the right, shifted down by +500px
        let mut sm = EdgeStateMachine::new(ScreenBounds {
            x: 0.0,
            y: 0.0,
            width: 1728.0,
            height: 1117.0,
        });
        sm.set_remote_nodes(vec![ScreenNode {
            device_id: "win-pc".into(),
            device_name: "Windows PC".into(),
            platform: PlatformKind::Windows,
            is_local: false,
            x: 1728.0,
            y: 500.0,
            width: 2560.0,
            height: 1440.0,
        }]);

        // Right edge at y = 200 is ABOVE the Windows screen (starts at y = 500) -> no switch
        assert_eq!(sm.on_local_cursor(1727.0, 200.0), EdgeAction::None);

        // Right edge at y = 860 is inside Windows screen (360 / 1440 = 0.25) -> switches cleanly
        let action = sm.on_local_cursor(1727.0, 860.0);
        assert_eq!(
            action,
            EdgeAction::SwitchToRemote {
                peer_id: "win-pc".into(),
                remote_entry_edge: Edge::Left,
                ratio: 0.25,
            }
        );

        // Emergency escape returns control immediately
        let esc = sm.on_key_check_escape(
            true,
            Modifiers {
                ctrl: true,
                alt: true,
                ..Default::default()
            },
        );
        assert_eq!(
            esc,
            EdgeAction::ReturnToLocal {
                reason: "emergency_hotkey"
            }
        );
    }

    #[test]
    fn snap_keeps_dragged_screen_flush_with_freeform_offset() {
        let anchor = ScreenBounds {
            x: 0.0,
            y: 0.0,
            width: 1728.0,
            height: 1117.0,
        };
        let dragged = ScreenBounds {
            x: 1850.0,
            y: 320.0,
            width: 2560.0,
            height: 1440.0,
        };
        let (sx, sy) = snap_to_anchor(&dragged, &anchor);
        assert_eq!(sx, 1728.0);
        assert_eq!(sy, 320.0);
    }

    #[test]
    fn heartbeat_timeout_recovers_local_control() {
        let mut sm = EdgeStateMachine::new(ScreenBounds {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        });
        sm.set_remote_nodes(vec![ScreenNode {
            device_id: "mac-mini".into(),
            device_name: "Mac mini".into(),
            platform: PlatformKind::MacOS,
            is_local: false,
            x: -1920.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        }]);
        sm.on_local_cursor(0.0, 450.0);

        let future = Instant::now() + Duration::from_secs(2);
        assert_eq!(
            sm.check_timeout(future),
            EdgeAction::ReturnToLocal {
                reason: "heartbeat_timeout"
            }
        );
        assert_eq!(sm.owner(), &ControlOwner::Local);
    }
}
