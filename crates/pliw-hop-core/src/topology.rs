use pliw_hop_protocol::{Edge, Modifiers, MonitorInfo, PlatformKind};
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

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub fn clamp_point(&self, x: f32, y: f32) -> (f32, f32) {
        (
            x.clamp(self.x, self.x + (self.width - 1.0).max(0.0)),
            y.clamp(self.y, self.y + (self.height - 1.0).max(0.0)),
        )
    }

    pub fn entry_point(&self, from_edge: Edge, ratio: f32) -> (f32, f32) {
        let r = ratio.clamp(0.0, 1.0);
        let inset = 16.0;
        match from_edge {
            Edge::Left => (self.x + inset, self.y + r * (self.height - 1.0).max(0.0)),
            Edge::Right => (
                self.x + self.width - inset - 1.0,
                self.y + r * (self.height - 1.0).max(0.0),
            ),
            Edge::Top => (self.x + r * (self.width - 1.0).max(0.0), self.y + inset),
            Edge::Bottom => (
                self.x + r * (self.width - 1.0).max(0.0),
                self.y + self.height - inset - 1.0,
            ),
        }
    }

    pub fn overlaps(&self, other: &ScreenBounds, margin: f32) -> bool {
        self.x < other.right() - margin
            && self.right() > other.x + margin
            && self.y < other.bottom() - margin
            && self.bottom() > other.y + margin
    }
}

/// Normalizes OS monitor coordinates so the top-left of the group is `(0, 0)`.
/// Returns `(normalized_monitors, total_width, total_height)`.
pub fn normalize_monitors(monitors: &[MonitorInfo]) -> (Vec<MonitorInfo>, f32, f32) {
    if monitors.is_empty() {
        let fallback = MonitorInfo {
            id: 1,
            name: "Display 1".to_string(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            is_primary: true,
        };
        return (vec![fallback], 1920.0, 1080.0);
    }
    let min_x = monitors.iter().map(|m| m.x).min().unwrap_or(0);
    let min_y = monitors.iter().map(|m| m.y).min().unwrap_or(0);
    let max_x = monitors
        .iter()
        .map(|m| m.x + m.width as i32)
        .max()
        .unwrap_or(1920);
    let max_y = monitors
        .iter()
        .map(|m| m.y + m.height as i32)
        .max()
        .unwrap_or(1080);

    let normalized = monitors
        .iter()
        .map(|m| MonitorInfo {
            id: m.id,
            name: m.name.clone(),
            x: m.x - min_x,
            y: m.y - min_y,
            width: m.width,
            height: m.height,
            is_primary: m.is_primary,
        })
        .collect();
    let total_w = (max_x - min_x).max(1) as f32;
    let total_h = (max_y - min_y).max(1) as f32;
    (normalized, total_w, total_h)
}

/// Computes the relative layout vector `(dx, dy)` to send in `Frame::LayoutSync`
/// when the sender (with local origin `sender_local`) places the peer at `peer_on_sender`.
pub fn compute_layout_sync_delta(
    sender_local: (f32, f32),
    peer_on_sender: (f32, f32),
) -> (f32, f32) {
    (
        sender_local.0 - peer_on_sender.0,
        sender_local.1 - peer_on_sender.1,
    )
}

/// Applies an incoming `Frame::LayoutSync { dx, dy }` on the receiver (with local origin
/// `receiver_local`) to obtain the exact mirrored position of the sender.
pub fn apply_layout_sync_delta(receiver_local: (f32, f32), dx: f32, dy: f32) -> (f32, f32) {
    (
        (receiver_local.0 + dx).round(),
        (receiver_local.1 + dy).round(),
    )
}

/// Checks whether a remote-controlled cursor moving from `prev` to `next` on the receiver's
/// `local_monitors` has crossed out of all local monitors into an adjacent monitor of `peer_node`.
/// Returns `Some((exit_edge_on_receiver, entry_ratio_on_peer_group))` when the cursor should return.
pub fn check_return_to_peer(
    local_monitors: &[ScreenBounds],
    peer_node: Option<&ScreenNode>,
    prev: (f32, f32),
    next: (f32, f32),
    fallback_edge: Option<Edge>,
    local_union: ScreenBounds,
) -> Option<(Edge, f32)> {
    // Still inside any physical monitor of this machine -> keep moving across local monitors
    if local_monitors.iter().any(|m| m.contains(next.0, next.1)) {
        return None;
    }

    if let Some(peer) = peer_node {
        let peer_group = peer.bounds();
        let peer_mons = peer.monitor_bounds();
        let tol = 12.0;

        // Find the local monitor the cursor was just in (or closest to `prev`)
        let lm = local_monitors
            .iter()
            .copied()
            .find(|m| m.contains(prev.0, prev.1))
            .or_else(|| {
                local_monitors.iter().copied().min_by(|a, b| {
                    let (ax, ay) = a.clamp_point(prev.0, prev.1);
                    let (bx, by) = b.clamp_point(prev.0, prev.1);
                    let da = (ax - prev.0).powi(2) + (ay - prev.1).powi(2);
                    let db = (bx - prev.0).powi(2) + (by - prev.1).powi(2);
                    da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                })
            });

        if let Some(lm) = lm {
            let mut crossed_edges = Vec::with_capacity(2);
            if next.0 < lm.x {
                crossed_edges.push(Edge::Left);
            } else if next.0 >= lm.right() {
                crossed_edges.push(Edge::Right);
            }
            if next.1 < lm.y {
                crossed_edges.push(Edge::Top);
            } else if next.1 >= lm.bottom() {
                crossed_edges.push(Edge::Bottom);
            }

            let mut any_peer_adjacent = false;
            for pm in &peer_mons {
                for lm_any in local_monitors {
                    if (pm.right() - lm_any.x).abs() <= tol
                        || (pm.x - lm_any.right()).abs() <= tol
                        || (pm.bottom() - lm_any.y).abs() <= tol
                        || (pm.y - lm_any.bottom()).abs() <= tol
                    {
                        any_peer_adjacent = true;
                    }
                }
            }

            for edge in crossed_edges {
                for pm in &peer_mons {
                    let hit_ratio = match edge {
                        Edge::Left => {
                            if (pm.right() - lm.x).abs() <= tol
                                && next.1 >= pm.y
                                && next.1 <= pm.bottom()
                            {
                                Some(((next.1 - peer_group.y) / peer_group.height).clamp(0.0, 1.0))
                            } else {
                                None
                            }
                        }
                        Edge::Right => {
                            if (pm.x - lm.right()).abs() <= tol
                                && next.1 >= pm.y
                                && next.1 <= pm.bottom()
                            {
                                Some(((next.1 - peer_group.y) / peer_group.height).clamp(0.0, 1.0))
                            } else {
                                None
                            }
                        }
                        Edge::Top => {
                            if (pm.bottom() - lm.y).abs() <= tol
                                && next.0 >= pm.x
                                && next.0 <= pm.right()
                            {
                                Some(((next.0 - peer_group.x) / peer_group.width).clamp(0.0, 1.0))
                            } else {
                                None
                            }
                        }
                        Edge::Bottom => {
                            if (pm.y - lm.bottom()).abs() <= tol
                                && next.0 >= pm.x
                                && next.0 <= pm.right()
                            {
                                Some(((next.0 - peer_group.x) / peer_group.width).clamp(0.0, 1.0))
                            } else {
                                None
                            }
                        }
                    };
                    if let Some(ratio) = hit_ratio {
                        return Some((edge, ratio));
                    }
                }
            }

            if any_peer_adjacent {
                return None;
            }
        }
    }

    // Fallback when peer has no adjacent edge (e.g. manual Test Hop)
    let edge = fallback_edge?;
    let crossed = match edge {
        Edge::Left => next.0 < local_union.x,
        Edge::Right => next.0 > local_union.right() - 1.0,
        Edge::Top => next.1 < local_union.y,
        Edge::Bottom => next.1 > local_union.bottom() - 1.0,
    };
    if !crossed {
        return None;
    }
    let ratio = match edge {
        Edge::Left | Edge::Right => {
            ((next.1 - local_union.y) / local_union.height).clamp(0.0, 1.0)
        }
        Edge::Top | Edge::Bottom => ((next.0 - local_union.x) / local_union.width).clamp(0.0, 1.0),
    };
    Some((edge, ratio))
}

/// Computes the bounding box of a set of monitor bounds.
pub fn union_bounds(monitors: &[ScreenBounds]) -> ScreenBounds {
    if monitors.is_empty() {
        return ScreenBounds {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
    }
    let min_x = monitors.iter().map(|m| m.x).fold(f32::INFINITY, f32::min);
    let min_y = monitors.iter().map(|m| m.y).fold(f32::INFINITY, f32::min);
    let max_x = monitors
        .iter()
        .map(ScreenBounds::right)
        .fold(f32::NEG_INFINITY, f32::max);
    let max_y = monitors
        .iter()
        .map(ScreenBounds::bottom)
        .fold(f32::NEG_INFINITY, f32::max);
    ScreenBounds {
        x: min_x,
        y: min_y,
        width: (max_x - min_x).max(1.0),
        height: (max_y - min_y).max(1.0),
    }
}

/// Clamps a point to the nearest point inside any real monitor in `monitors`.
pub fn clamp_point_in_monitors(monitors: &[ScreenBounds], x: f32, y: f32) -> (f32, f32) {
    if monitors.is_empty() {
        return (x, y);
    }
    for m in monitors {
        if m.contains(x, y) {
            return (x, y);
        }
    }
    let mut best = monitors[0].clamp_point(x, y);
    let mut best_dist = f32::INFINITY;
    for m in monitors {
        let (cx, cy) = m.clamp_point(x, y);
        let dx = cx - x;
        let dy = cy - y;
        let dist = dx * dx + dy * dy;
        if dist < best_dist {
            best_dist = dist;
            best = (cx, cy);
        }
    }
    best
}

/// A device (1 or more physical monitors) positioned in 2D virtual desktop coordinates.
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
    #[serde(default)]
    pub monitors: Vec<MonitorInfo>,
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

    /// Returns each physical monitor positioned in virtual desktop space.
    pub fn monitor_bounds(&self) -> Vec<ScreenBounds> {
        if self.monitors.is_empty() {
            return vec![self.bounds()];
        }
        self.monitors
            .iter()
            .map(|m| ScreenBounds {
                x: self.x + m.x as f32,
                y: self.y + m.y as f32,
                width: m.width as f32,
                height: m.height as f32,
            })
            .collect()
    }
}

/// Snaps a single rectangle `moving` flush against `anchor`.
pub fn snap_to_anchor(moving: &ScreenBounds, anchor: &ScreenBounds) -> (f32, f32) {
    let min_overlap_y = (moving.height.min(anchor.height) * 0.2).max(40.0);
    let min_overlap_x = (moving.width.min(anchor.width) * 0.2).max(40.0);

    let clamped_y = moving.y.clamp(
        anchor.y - moving.height + min_overlap_y,
        anchor.bottom() - min_overlap_y,
    );
    let clamped_x = moving.x.clamp(
        anchor.x - moving.width + min_overlap_x,
        anchor.right() - min_overlap_x,
    );

    let candidates = [
        (anchor.right(), clamped_y),
        (anchor.x - moving.width, clamped_y),
        (clamped_x, anchor.bottom()),
        (clamped_x, anchor.y - moving.height),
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

/// Snaps a multi-monitor device group (`moving_group` containing `moving_monitors` in desktop space)
/// flush against the closest non-overlapping edge of `anchor_monitors`.
pub fn snap_to_anchor_multi(
    moving_group: &ScreenBounds,
    moving_monitors: &[ScreenBounds],
    anchor_monitors: &[ScreenBounds],
) -> (f32, f32) {
    if moving_monitors.is_empty() || anchor_monitors.is_empty() {
        let anchor_union = union_bounds(anchor_monitors);
        return snap_to_anchor(moving_group, &anchor_union);
    }

    let mut best_shift: Option<(f32, f32)> = None;
    let mut best_dist = f32::INFINITY;

    for m in moving_monitors {
        for a in anchor_monitors {
            let min_overlap_y = (m.height.min(a.height) * 0.2).max(40.0);
            let min_overlap_x = (m.width.min(a.width) * 0.2).max(40.0);

            let clamped_y = m
                .y
                .clamp(a.y - m.height + min_overlap_y, a.bottom() - min_overlap_y);
            let clamped_x = m
                .x
                .clamp(a.x - m.width + min_overlap_x, a.right() - min_overlap_x);

            let shifts = [
                (a.right() - m.x, clamped_y - m.y),
                (a.x - m.width - m.x, clamped_y - m.y),
                (clamped_x - m.x, a.bottom() - m.y),
                (clamped_x - m.x, a.y - m.height - m.y),
            ];

            for (dx, dy) in shifts {
                let overlaps_any = moving_monitors.iter().any(|mm| {
                    let shifted = ScreenBounds {
                        x: mm.x + dx,
                        y: mm.y + dy,
                        width: mm.width,
                        height: mm.height,
                    };
                    anchor_monitors.iter().any(|am| shifted.overlaps(am, 1.0))
                });
                if overlaps_any {
                    continue;
                }
                let dist = dx * dx + dy * dy;
                if dist < best_dist {
                    best_dist = dist;
                    best_shift = Some((dx, dy));
                }
            }
        }
    }

    if let Some((dx, dy)) = best_shift {
        ((moving_group.x + dx).round(), (moving_group.y + dy).round())
    } else {
        let anchor_union = union_bounds(anchor_monitors);
        snap_to_anchor(moving_group, &anchor_union)
    }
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
    local_monitors: Vec<ScreenBounds>,
    remote_nodes: Vec<ScreenNode>,
    owner: ControlOwner,
    last_heartbeat: Instant,
    edge_threshold_px: f32,
    adjacency_tolerance_px: f32,
}

impl EdgeStateMachine {
    pub fn new(local_bounds: ScreenBounds) -> Self {
        Self {
            local_monitors: vec![local_bounds],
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
        self.local_monitors = vec![bounds];
    }

    pub fn set_local_monitors(&mut self, monitors: Vec<ScreenBounds>) {
        if !monitors.is_empty() {
            self.local_monitors = monitors;
        }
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

    fn has_adjacent_local_monitor(&self, current_idx: usize, edge: Edge, x: f32, y: f32) -> bool {
        let lb = self.local_monitors[current_idx];
        let tol = self.adjacency_tolerance_px;
        for (idx, other) in self.local_monitors.iter().enumerate() {
            if idx == current_idx {
                continue;
            }
            let touches = match edge {
                Edge::Right => {
                    (other.x - lb.right()).abs() <= tol && y >= other.y && y <= other.bottom()
                }
                Edge::Left => {
                    (other.right() - lb.x).abs() <= tol && y >= other.y && y <= other.bottom()
                }
                Edge::Bottom => {
                    (other.y - lb.bottom()).abs() <= tol && x >= other.x && x <= other.right()
                }
                Edge::Top => {
                    (other.bottom() - lb.y).abs() <= tol && x >= other.x && x <= other.right()
                }
            };
            if touches {
                return true;
            }
        }
        false
    }

    /// Evaluates cursor position in local virtual desktop coordinates against all positioned remote monitors.
    pub fn on_local_cursor(&mut self, x: f32, y: f32) -> EdgeAction {
        if !matches!(self.owner, ControlOwner::Local) || self.local_monitors.is_empty() {
            return EdgeAction::None;
        }

        // Find the local monitor currently containing (or closest to) the cursor
        let current_idx = self
            .local_monitors
            .iter()
            .position(|m| m.contains(x, y))
            .unwrap_or_else(|| {
                let mut best_i = 0;
                let mut best_d = f32::INFINITY;
                for (i, m) in self.local_monitors.iter().enumerate() {
                    let (cx, cy) = m.clamp_point(x, y);
                    let d = (cx - x) * (cx - x) + (cy - y) * (cy - y);
                    if d < best_d {
                        best_d = d;
                        best_i = i;
                    }
                }
                best_i
            });

        let lb = self.local_monitors[current_idx];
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

        // Do not trigger remote hop on an internal seam between two local monitors
        if self.has_adjacent_local_monitor(current_idx, edge, x, y) {
            return EdgeAction::None;
        }

        for node in &self.remote_nodes {
            let group_bounds = node.bounds();
            for rb in node.monitor_bounds() {
                let matched_ratio = match edge {
                    Edge::Right => {
                        if (rb.x - lb.right()).abs() <= tol && y >= rb.y && y <= rb.bottom() {
                            Some(((y - group_bounds.y) / group_bounds.height).clamp(0.0, 1.0))
                        } else {
                            None
                        }
                    }
                    Edge::Left => {
                        if (rb.right() - lb.x).abs() <= tol && y >= rb.y && y <= rb.bottom() {
                            Some(((y - group_bounds.y) / group_bounds.height).clamp(0.0, 1.0))
                        } else {
                            None
                        }
                    }
                    Edge::Bottom => {
                        if (rb.y - lb.bottom()).abs() <= tol && x >= rb.x && x <= rb.right() {
                            Some(((x - group_bounds.x) / group_bounds.width).clamp(0.0, 1.0))
                        } else {
                            None
                        }
                    }
                    Edge::Top => {
                        if (rb.bottom() - lb.y).abs() <= tol && x >= rb.x && x <= rb.right() {
                            Some(((x - group_bounds.x) / group_bounds.width).clamp(0.0, 1.0))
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
            monitors: vec![],
        }]);

        assert_eq!(sm.on_local_cursor(1727.0, 200.0), EdgeAction::None);

        let action = sm.on_local_cursor(1727.0, 860.0);
        assert_eq!(
            action,
            EdgeAction::SwitchToRemote {
                peer_id: "win-pc".into(),
                remote_entry_edge: Edge::Left,
                ratio: 0.25,
            }
        );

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
    fn internal_seam_between_two_local_monitors_does_not_hop() {
        let mut sm = EdgeStateMachine::new(ScreenBounds {
            x: 0.0,
            y: 0.0,
            width: 3840.0,
            height: 1080.0,
        });
        sm.set_local_monitors(vec![
            ScreenBounds {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            },
            ScreenBounds {
                x: 1920.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            },
        ]);
        sm.set_remote_nodes(vec![ScreenNode {
            device_id: "mac".into(),
            device_name: "MacBook".into(),
            platform: PlatformKind::MacOS,
            is_local: false,
            x: 3840.0,
            y: 0.0,
            width: 1728.0,
            height: 1117.0,
            monitors: vec![],
        }]);

        // Crossing internal seam at x = 1919.0 must NOT hop
        assert_eq!(sm.on_local_cursor(1919.0, 500.0), EdgeAction::None);

        // Crossing outer right edge of Monitor 2 at x = 3839.0 MUST hop to Mac
        assert!(matches!(
            sm.on_local_cursor(3839.0, 500.0),
            EdgeAction::SwitchToRemote { peer_id, .. } if peer_id == "mac"
        ));
    }

    #[test]
    fn snap_multi_monitor_group_keeps_flush_without_overlap() {
        let anchor = vec![ScreenBounds {
            x: 0.0,
            y: 0.0,
            width: 1728.0,
            height: 1117.0,
        }];
        let moving_group = ScreenBounds {
            x: 1850.0,
            y: 120.0,
            width: 3840.0,
            height: 1080.0,
        };
        let moving_monitors = vec![
            ScreenBounds {
                x: 1850.0,
                y: 120.0,
                width: 1920.0,
                height: 1080.0,
            },
            ScreenBounds {
                x: 3770.0,
                y: 120.0,
                width: 1920.0,
                height: 1080.0,
            },
        ];
        let (sx, sy) = snap_to_anchor_multi(&moving_group, &moving_monitors, &anchor);
        assert_eq!(sx, 1728.0);
        assert_eq!(sy, 120.0);
    }

    #[test]
    fn layout_sync_mirrors_exact_relative_position_across_multi_monitor_origins() {
        // Mac at (0, 0) places 2-monitor Windows (whose own local origin is -1920, 0) at (1728, 24)
        let mac_local = (0.0, 0.0);
        let win_on_mac = (1728.0, 24.0);
        let (dx, dy) = compute_layout_sync_delta(mac_local, win_on_mac);
        assert_eq!((dx, dy), (-1728.0, -24.0));

        let win_local = (-1920.0, 0.0);
        let mac_on_win = apply_layout_sync_delta(win_local, dx, dy);
        // Mac (width 1728) sits at x = -3648, flush against Windows left monitor at x = -1920
        assert_eq!(mac_on_win, (-3648.0, -24.0));

        // Roundtrip back from Windows to Mac recovers the exact original position
        let (dx_back, dy_back) = compute_layout_sync_delta(win_local, mac_on_win);
        assert_eq!(apply_layout_sync_delta(mac_local, dx_back, dy_back), win_on_mac);
    }

    #[test]
    fn return_to_peer_allows_crossing_between_two_windows_monitors_and_returns_at_exact_mac_edge() {
        let win_monitors = vec![
            ScreenBounds {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            },
            ScreenBounds {
                x: 1920.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            },
        ];
        let win_union = union_bounds(&win_monitors);
        // Mac placed above Windows Monitor 2 (x = 1920..3648, y = -1117..0)
        let mac_node = ScreenNode {
            device_id: "mac".into(),
            device_name: "MacBook".into(),
            platform: PlatformKind::MacOS,
            is_local: false,
            x: 1920.0,
            y: -1117.0,
            width: 1728.0,
            height: 1117.0,
            monitors: vec![],
        };

        // Moving between Monitor 1 and Monitor 2 stays on Windows
        assert_eq!(
            check_return_to_peer(
                &win_monitors,
                Some(&mac_node),
                (1910.0, 500.0),
                (1930.0, 500.0),
                Some(Edge::Top),
                win_union
            ),
            None
        );

        // Hitting top of Monitor 1 (where Mac is NOT placed) does NOT return
        assert_eq!(
            check_return_to_peer(
                &win_monitors,
                Some(&mac_node),
                (500.0, 5.0),
                (500.0, -4.0),
                Some(Edge::Top),
                win_union
            ),
            None
        );

        // Crossing top of Monitor 2 at x = 2784 (midpoint of Mac: 1920 + 864) returns to Mac at ratio 0.5
        let ret = check_return_to_peer(
            &win_monitors,
            Some(&mac_node),
            (2784.0, 4.0),
            (2784.0, -3.0),
            Some(Edge::Top),
            win_union,
        );
        assert_eq!(ret, Some((Edge::Top, 0.5)));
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
            monitors: vec![],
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
