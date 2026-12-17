use pliw_hop_protocol::{Edge, Modifiers};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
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
    pub fn clamp_point(&self, x: f32, y: f32) -> (f32, f32) {
        (
            x.clamp(self.x, self.x + self.width - 1.0),
            y.clamp(self.y, self.y + self.height - 1.0),
        )
    }

    pub fn entry_point(&self, from_edge: Edge, ratio: f32) -> (f32, f32) {
        let r = ratio.clamp(0.0, 1.0);
        match from_edge {
            Edge::Left => (self.x + 2.0, self.y + r * (self.height - 1.0)),
            Edge::Right => (self.x + self.width - 3.0, self.y + r * (self.height - 1.0)),
            Edge::Top => (self.x + r * (self.width - 1.0), self.y + 2.0),
            Edge::Bottom => (self.x + r * (self.width - 1.0), self.y + self.height - 3.0),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PeerPlacement {
    pub peer_id: String,
    pub edge: Edge,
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
    bounds: ScreenBounds,
    neighbors: HashMap<Edge, String>,
    owner: ControlOwner,
    last_heartbeat: Instant,
    edge_threshold_px: f32,
}

impl EdgeStateMachine {
    pub fn new(bounds: ScreenBounds) -> Self {
        Self {
            bounds,
            neighbors: HashMap::new(),
            owner: ControlOwner::Local,
            last_heartbeat: Instant::now(),
            edge_threshold_px: 1.0,
        }
    }

    pub fn set_bounds(&mut self, bounds: ScreenBounds) {
        self.bounds = bounds;
    }

    pub fn set_neighbor(&mut self, edge: Edge, peer_id: String) {
        self.neighbors.insert(edge, peer_id);
    }

    pub fn clear_neighbor(&mut self, edge: Edge) {
        self.neighbors.remove(&edge);
    }

    pub fn owner(&self) -> &ControlOwner {
        &self.owner
    }

    pub fn record_heartbeat(&mut self) {
        self.last_heartbeat = Instant::now();
    }

    /// Evaluates cursor position when Local owns control.
    pub fn on_local_cursor(&mut self, x: f32, y: f32) -> EdgeAction {
        if !matches!(self.owner, ControlOwner::Local) {
            return EdgeAction::None;
        }

        let hit = if x <= self.bounds.x + self.edge_threshold_px {
            let ratio = ((y - self.bounds.y) / self.bounds.height).clamp(0.0, 1.0);
            Some((Edge::Left, ratio))
        } else if x >= self.bounds.x + self.bounds.width - 1.0 - self.edge_threshold_px {
            let ratio = ((y - self.bounds.y) / self.bounds.height).clamp(0.0, 1.0);
            Some((Edge::Right, ratio))
        } else if y <= self.bounds.y + self.edge_threshold_px {
            let ratio = ((x - self.bounds.x) / self.bounds.width).clamp(0.0, 1.0);
            Some((Edge::Top, ratio))
        } else if y >= self.bounds.y + self.bounds.height - 1.0 - self.edge_threshold_px {
            let ratio = ((x - self.bounds.x) / self.bounds.width).clamp(0.0, 1.0);
            Some((Edge::Bottom, ratio))
        } else {
            None
        };

        if let Some((edge, ratio)) = hit {
            if let Some(peer_id) = self.neighbors.get(&edge).cloned() {
                self.owner = ControlOwner::Remote {
                    peer_id: peer_id.clone(),
                    entered_via: edge,
                };
                self.last_heartbeat = Instant::now();
                return EdgeAction::SwitchToRemote {
                    peer_id,
                    remote_entry_edge: edge.opposite(),
                    ratio,
                };
            }
        }

        EdgeAction::None
    }

    /// Emergency escape hotkey: Ctrl + Alt + Esc (keycode 27 / 53).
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

    /// Auto-releases remote control if the peer stops responding.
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
    fn switches_to_remote_on_right_edge_and_returns_on_escape() {
        let mut sm = EdgeStateMachine::new(ScreenBounds {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        });
        sm.set_neighbor(Edge::Right, "win-pc".into());

        // Middle of screen: no switch
        assert_eq!(sm.on_local_cursor(960.0, 540.0), EdgeAction::None);

        // Hit right edge at vertical midpoint
        let action = sm.on_local_cursor(1919.0, 540.0);
        assert_eq!(
            action,
            EdgeAction::SwitchToRemote {
                peer_id: "win-pc".into(),
                remote_entry_edge: Edge::Left,
                ratio: 0.5,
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
        assert_eq!(sm.owner(), &ControlOwner::Local);
    }

    #[test]
    fn heartbeat_timeout_recovers_local_control() {
        let mut sm = EdgeStateMachine::new(ScreenBounds {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        });
        sm.set_neighbor(Edge::Left, "mac-mini".into());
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
