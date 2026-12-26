use crate::config::{save_config, KnownPeer, PersistedConfig};
use pliw_hop_core::{
    apply_layout_sync_delta, check_return_to_peer, clamp_point_in_monitors,
    compute_layout_sync_delta, hash_pin, normalize_monitors, read_frame, sha256_hex,
    translate_keycode, union_bounds, write_frame, ControlOwner, DiscoveryService, EdgeAction,
    EdgeStateMachine, PairingState, ScreenBounds, ScreenNode, DEFAULT_PORT,
};
use pliw_hop_platform::{
    create_backend, start_input_capture, CaptureDecision, CapturedEvent, ClipboardBridge,
};
use pliw_hop_protocol::{Edge, Frame, MonitorInfo, PlatformKind, PROTOCOL_VERSION};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

pub struct FastRouting {
    pub edge_sm: EdgeStateMachine,
    pub sessions: HashMap<String, mpsc::UnboundedSender<Frame>>,
}

/// Ultra-low-latency state shared with the real-time OS input hook.
/// Never touched by display enumeration, mDNS queries, disk persistence, or clipboard I/O.
pub struct FastInputState {
    pub sharing_enabled: AtomicBool,
    pub receiving_remote: AtomicBool,
    pub has_sessions: AtomicBool,
    pub swap_cmd_ctrl: AtomicBool,
    pub sync_clipboard: AtomicBool,
    pub layout_epoch: AtomicU64,
    pub routing: Mutex<FastRouting>,
}

impl FastInputState {
    pub fn new(
        local_bounds: ScreenBounds,
        local_monitors: Vec<ScreenBounds>,
        swap_cmd_ctrl: bool,
        sync_clipboard: bool,
    ) -> Self {
        let mut edge_sm = EdgeStateMachine::new(local_bounds);
        edge_sm.set_local_monitors(local_monitors);
        Self {
            sharing_enabled: AtomicBool::new(false),
            receiving_remote: AtomicBool::new(false),
            has_sessions: AtomicBool::new(false),
            swap_cmd_ctrl: AtomicBool::new(swap_cmd_ctrl),
            sync_clipboard: AtomicBool::new(sync_clipboard),
            layout_epoch: AtomicU64::new(1),
            routing: Mutex::new(FastRouting {
                edge_sm,
                sessions: HashMap::new(),
            }),
        }
    }

    pub fn owner_label(&self) -> String {
        let Ok(guard) = self.routing.lock() else {
            return "local".to_string();
        };
        match guard.edge_sm.owner() {
            ControlOwner::Local => "local".to_string(),
            ControlOwner::Remote { peer_id, .. } => format!("remote:{peer_id}"),
        }
    }

    pub fn return_to_local(&self) {
        if let Ok(mut guard) = self.routing.lock() {
            guard.edge_sm.return_to_local();
        }
    }

    pub fn record_heartbeat(&self) {
        if let Ok(mut guard) = self.routing.lock() {
            guard.edge_sm.record_heartbeat();
        }
    }
}

pub fn spawn_clipboard_worker(
    fast: Arc<FastInputState>,
) -> mpsc::UnboundedSender<mpsc::UnboundedSender<Frame>> {
    let (tx, mut rx) = mpsc::unbounded_channel::<mpsc::UnboundedSender<Frame>>();
    let last_hash = Arc::new(Mutex::new(None::<String>));

    std::thread::spawn(move || {
        while let Some(peer_tx) = rx.blocking_recv() {
            if !fast.sync_clipboard.load(Ordering::Relaxed) {
                continue;
            }
            let Ok(text) = ClipboardBridge::get_text() else {
                continue;
            };
            if text.is_empty() || text.len() > 256 * 1024 {
                continue;
            }
            let hash = sha256_hex(text.as_bytes());
            let should_send = if let Ok(mut guard) = last_hash.lock() {
                if guard.as_deref() != Some(hash.as_str()) {
                    *guard = Some(hash.clone());
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if should_send {
                let _ = peer_tx.send(Frame::ClipboardText { text, sha256: hash });
            }
        }
    });

    tx
}

pub struct PeerSession {
    pub tx: mpsc::UnboundedSender<Frame>,
    pub platform: PlatformKind,
    pub device_name: String,
    pub monitors: Vec<MonitorInfo>,
}

pub struct AppState {
    pub config_path: PathBuf,
    pub device_id: String,
    pub device_name: String,
    pub port: u16,
    pub sharing_enabled: bool,
    pub swap_cmd_ctrl: bool,
    pub sync_clipboard: bool,
    pub last_clipboard_hash: Option<String>,
    pub pairing: PairingState,
    pub peer_positions: HashMap<String, (f32, f32)>,
    pub known_peers: HashMap<String, KnownPeer>,
    pub manually_disconnected: HashSet<String>,
    pub discovery: Option<DiscoveryService>,
    pub sessions: HashMap<String, PeerSession>,
    pub fast: Arc<FastInputState>,
    pub clip_worker_tx: mpsc::UnboundedSender<mpsc::UnboundedSender<Frame>>,
    pub local_bounds: ScreenBounds,
    pub local_monitors: Vec<MonitorInfo>,
    pub capture_started: bool,
    pub capture_error: Option<String>,
    pub receiving_remote: bool,
}

impl AppState {
    pub fn persist(&self) {
        let cfg = PersistedConfig {
            device_id: self.device_id.clone(),
            active_pin: self.pairing.active_pin.clone(),
            require_pin: self.pairing.require_pin,
            last_connected_pin: self.pairing.last_connected_pin.clone(),
            swap_cmd_ctrl: self.swap_cmd_ctrl,
            sync_clipboard: self.sync_clipboard,
            peer_positions: self.peer_positions.clone(),
            trusted_peers: self.pairing.trusted_peers.iter().cloned().collect(),
            known_peers: self.known_peers.clone(),
        };
        let _ = save_config(&self.config_path, &cfg);
    }

    pub fn local_monitor_bounds(&self) -> Vec<ScreenBounds> {
        if self.local_monitors.is_empty() {
            return vec![self.local_bounds];
        }
        self.local_monitors
            .iter()
            .map(|m| ScreenBounds {
                x: m.x as f32,
                y: m.y as f32,
                width: m.width as f32,
                height: m.height as f32,
            })
            .collect()
    }
}

pub type SharedState = Arc<Mutex<AppState>>;

pub fn build_connected_remote_nodes(guard: &AppState) -> Vec<ScreenNode> {
    let local = guard.local_bounds;
    let mut next_x = local.right();
    let mut session_ids: Vec<&String> = guard.sessions.keys().collect();
    session_ids.sort();

    let mut nodes = Vec::new();
    for peer_id in session_ids {
        let Some(session) = guard.sessions.get(peer_id) else {
            continue;
        };
        let raw_monitors = if !session.monitors.is_empty() {
            session.monitors.clone()
        } else if let Some(kp) = guard.known_peers.get(peer_id) {
            kp.monitors.clone()
        } else {
            vec![]
        };

        let (norm_monitors, w, h) = normalize_monitors(&raw_monitors);
        let (x, y) = guard
            .peer_positions
            .get(peer_id)
            .copied()
            .unwrap_or_else(|| {
                let pos = (next_x, local.y + (local.height - h) * 0.5);
                next_x += w;
                (pos.0.round(), pos.1.round())
            });

        nodes.push(ScreenNode {
            device_id: peer_id.clone(),
            device_name: session.device_name.clone(),
            platform: session.platform,
            is_local: false,
            x,
            y,
            width: w,
            height: h,
            monitors: norm_monitors,
        });
    }
    nodes
}

pub fn sync_edge_nodes(guard: &mut AppState) {
    let local_mons = guard.local_monitor_bounds();
    guard.local_bounds = union_bounds(&local_mons);
    let nodes = build_connected_remote_nodes(guard);
    let session_txs: HashMap<String, mpsc::UnboundedSender<Frame>> = guard
        .sessions
        .iter()
        .map(|(k, v)| (k.clone(), v.tx.clone()))
        .collect();

    guard
        .fast
        .sharing_enabled
        .store(guard.sharing_enabled, Ordering::Relaxed);
    guard
        .fast
        .receiving_remote
        .store(guard.receiving_remote, Ordering::Relaxed);
    guard
        .fast
        .has_sessions
        .store(!session_txs.is_empty(), Ordering::Relaxed);
    guard
        .fast
        .swap_cmd_ctrl
        .store(guard.swap_cmd_ctrl, Ordering::Relaxed);
    guard
        .fast
        .sync_clipboard
        .store(guard.sync_clipboard, Ordering::Relaxed);

    if let Ok(mut routing) = guard.fast.routing.lock() {
        routing.edge_sm.set_local_monitors(local_mons);
        routing.edge_sm.set_remote_nodes(nodes);
        routing.sessions = session_txs;
    }
    guard.fast.layout_epoch.fetch_add(1, Ordering::Relaxed);
}

pub fn send_layout_sync(guard: &AppState, peer_id: &str) {
    let (Some(&peer_pos), Some(session)) = (
        guard.peer_positions.get(peer_id),
        guard.sessions.get(peer_id),
    ) else {
        return;
    };
    let (dx, dy) = compute_layout_sync_delta(
        (guard.local_bounds.x, guard.local_bounds.y),
        peer_pos,
    );
    let _ = session.tx.send(Frame::LayoutSync { dx, dy });
}

pub fn ensure_capture_started(state: SharedState) -> Result<(), String> {
    let (fast, clip_tx) = {
        let guard = state.lock().map_err(|e| e.to_string())?;
        if guard.capture_started {
            return Ok(());
        }
        (Arc::clone(&guard.fast), guard.clip_worker_tx.clone())
    };

    let backend = create_backend();

    let result = start_input_capture(Box::new(move |ev: CapturedEvent| {
        // Ultra-fast lock-free exit (~2ns): zero impact on OS mouse during local use!
        if !fast.sharing_enabled.load(Ordering::Relaxed)
            || fast.receiving_remote.load(Ordering::Relaxed)
            || !fast.has_sessions.load(Ordering::Relaxed)
        {
            return CaptureDecision::PassThrough;
        }

        let Ok(mut routing) = fast.routing.lock() else {
            return CaptureDecision::PassThrough;
        };

        if let EdgeAction::ReturnToLocal { .. } = routing.edge_sm.check_timeout(Instant::now()) {
            let _ = backend.set_cursor_locked(false);
            return CaptureDecision::PassThrough;
        }

        match ev {
            CapturedEvent::MouseMove { x, y, dx, dy } => match routing.edge_sm.owner().clone() {
                ControlOwner::Local => {
                    if let EdgeAction::SwitchToRemote {
                        peer_id,
                        remote_entry_edge,
                        ratio,
                    } = routing.edge_sm.on_local_cursor(x, y)
                    {
                        if let Some(tx) = routing.sessions.get(&peer_id).cloned() {
                            let _ = tx.send(Frame::EnterScreen {
                                from_edge: remote_entry_edge,
                                ratio,
                            });
                            let _ = clip_tx.send(tx);
                            let _ = backend.set_cursor_locked(true);
                            return CaptureDecision::Suppress;
                        }
                        routing.edge_sm.return_to_local();
                    }
                    CaptureDecision::PassThrough
                }
                ControlOwner::Remote { peer_id, .. } => {
                    if let Some(tx) = routing.sessions.get(&peer_id) {
                        if dx != 0.0 || dy != 0.0 {
                            let _ = tx.send(Frame::MouseMoveDelta { dx, dy });
                        }
                        CaptureDecision::Suppress
                    } else {
                        routing.edge_sm.return_to_local();
                        let _ = backend.set_cursor_locked(false);
                        CaptureDecision::PassThrough
                    }
                }
            },
            CapturedEvent::MouseButton { button, pressed } => {
                if let ControlOwner::Remote { peer_id, .. } = routing.edge_sm.owner().clone() {
                    if let Some(tx) = routing.sessions.get(&peer_id) {
                        let _ = tx.send(Frame::MouseButton { button, pressed });
                        return CaptureDecision::Suppress;
                    }
                }
                CaptureDecision::PassThrough
            }
            CapturedEvent::MouseWheel { dx, dy } => {
                if let ControlOwner::Remote { peer_id, .. } = routing.edge_sm.owner().clone() {
                    if let Some(tx) = routing.sessions.get(&peer_id) {
                        let _ = tx.send(Frame::MouseWheel { dx, dy });
                        return CaptureDecision::Suppress;
                    }
                }
                CaptureDecision::PassThrough
            }
            CapturedEvent::Key {
                keycode,
                pressed,
                modifiers,
            } => {
                let is_esc = keycode == 53 || keycode == 0x1B;
                if let EdgeAction::ReturnToLocal { .. } =
                    routing.edge_sm.on_key_check_escape(is_esc, modifiers)
                {
                    let _ = backend.set_cursor_locked(false);
                    return CaptureDecision::Suppress;
                }
                if let ControlOwner::Remote { peer_id, .. } = routing.edge_sm.owner().clone() {
                    if let Some(tx) = routing.sessions.get(&peer_id) {
                        let _ = tx.send(Frame::KeyEvent {
                            keycode,
                            pressed,
                            modifiers,
                        });
                        return CaptureDecision::Suppress;
                    }
                }
                CaptureDecision::PassThrough
            }
        }
    }));

    match result {
        Ok(()) => {
            if let Ok(mut guard) = state.lock() {
                guard.capture_started = true;
                guard.capture_error = None;
            }
            Ok(())
        }
        Err(e) => {
            let msg = e.to_string();
            if let Ok(mut guard) = state.lock() {
                guard.capture_error = Some(msg.clone());
            }
            Err(msg)
        }
    }
}

pub fn trigger_test_hop(state: SharedState, peer_id: String) -> Result<(), String> {
    ensure_capture_started(Arc::clone(&state))?;
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    let tx = guard
        .sessions
        .get(&peer_id)
        .map(|s| s.tx.clone())
        .ok_or_else(|| "Peer is not connected".to_string())?;
    let _ = guard.clip_worker_tx.send(tx.clone());
    tx.send(Frame::EnterScreen {
        from_edge: Edge::Left,
        ratio: 0.5,
    })
    .map_err(|e| e.to_string())?;
    guard.sharing_enabled = true;
    sync_edge_nodes(&mut guard);
    if let Ok(mut routing) = guard.fast.routing.lock() {
        routing.edge_sm.force_remote(peer_id, Edge::Right);
    }
    let backend = create_backend();
    let _ = backend.set_cursor_locked(true);
    Ok(())
}

pub fn spawn_tcp_server(state: SharedState) {
    tauri::async_runtime::spawn(async move {
        let port = state.lock().map(|g| g.port).unwrap_or(DEFAULT_PORT);
        let addr = format!("0.0.0.0:{port}");
        let Ok(listener) = TcpListener::bind(&addr).await else {
            return;
        };

        loop {
            let Ok((stream, remote_addr)) = listener.accept().await else {
                continue;
            };
            let state_conn = Arc::clone(&state);
            let remote_ip = remote_addr.ip().to_string();
            tauri::async_runtime::spawn(async move {
                let _ = handle_incoming_connection(state_conn, stream, remote_ip).await;
            });
        }
    });
}

pub fn spawn_auto_reconnect_loop(state: SharedState) {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(4));
        loop {
            interval.tick().await;

            let discovery_peers = {
                let discovery_opt = state
                    .lock()
                    .ok()
                    .and_then(|g| g.discovery.as_ref().map(|d| d.list_peers()));
                discovery_opt.unwrap_or_default()
            };
            let discovered_map: HashMap<String, _> = discovery_peers
                .into_iter()
                .map(|p| (p.device_id.clone(), p))
                .collect();

            let candidates: Vec<(String, String, u16)> = {
                let Ok(guard) = state.lock() else {
                    continue;
                };
                guard
                    .known_peers
                    .values()
                    .filter(|kp| {
                        kp.auto_connect
                            && !guard.sessions.contains_key(&kp.device_id)
                            && !guard.manually_disconnected.contains(&kp.device_id)
                    })
                    .filter_map(|kp| {
                        if let Some(dp) = discovered_map.get(&kp.device_id) {
                            Some((kp.device_id.clone(), dp.host.clone(), dp.port))
                        } else if !kp.last_host.is_empty() && kp.last_port > 0 {
                            Some((kp.device_id.clone(), kp.last_host.clone(), kp.last_port))
                        } else {
                            None
                        }
                    })
                    .collect()
            };

            for (peer_id, host, port) in candidates {
                let still_needed = state
                    .lock()
                    .map(|g| {
                        !g.sessions.contains_key(&peer_id)
                            && !g.manually_disconnected.contains(&peer_id)
                    })
                    .unwrap_or(false);
                if !still_needed {
                    continue;
                }
                let _ = connect_by_address(Arc::clone(&state), host, port, String::new()).await;
            }
        }
    });
}

async fn handle_incoming_connection(
    state: SharedState,
    mut stream: TcpStream,
    remote_ip: String,
) -> Result<(), String> {
    let _ = stream.set_nodelay(true);

    let first = read_frame(&mut stream).await.map_err(|e| e.to_string())?;
    let (peer_id, peer_name, peer_platform, peer_monitors) = match first {
        Frame::Hello {
            device_id,
            device_name,
            platform,
            screen_width,
            screen_height,
            monitors,
            ..
        } => {
            let mons = if monitors.is_empty() {
                vec![MonitorInfo {
                    id: 1,
                    name: "Display 1".into(),
                    x: 0,
                    y: 0,
                    width: screen_width.max(1),
                    height: screen_height.max(1),
                    is_primary: true,
                }]
            } else {
                monitors
            };
            (device_id, device_name, platform, mons)
        }
        _ => return Err("expected Hello frame".into()),
    };

    let second = read_frame(&mut stream).await.map_err(|e| e.to_string())?;
    let (accepted, local_hello) = match second {
        Frame::PairRequest {
            device_id,
            pin_hash,
            ..
        } => {
            let mut guard = state.lock().map_err(|e| e.to_string())?;
            let ok = guard.pairing.is_trusted(&device_id)
                || guard.pairing.authorize(&device_id, &pin_hash);
            if ok {
                guard.manually_disconnected.remove(&peer_id);
                guard.known_peers.insert(
                    peer_id.clone(),
                    KnownPeer {
                        device_id: peer_id.clone(),
                        device_name: peer_name.clone(),
                        platform: peer_platform,
                        last_host: remote_ip.clone(),
                        last_port: DEFAULT_PORT,
                        auto_connect: true,
                        monitors: peer_monitors.clone(),
                    },
                );
                guard.persist();
            }
            let hello = Frame::Hello {
                device_id: guard.device_id.clone(),
                device_name: guard.device_name.clone(),
                platform: PlatformKind::current(),
                protocol_version: PROTOCOL_VERSION,
                screen_width: guard.local_bounds.width.round() as u32,
                screen_height: guard.local_bounds.height.round() as u32,
                monitors: guard.local_monitors.clone(),
            };
            (ok, hello)
        }
        _ => return Err("expected PairRequest frame".into()),
    };

    let resp = Frame::PairResponse {
        accepted,
        reason: if accepted {
            None
        } else {
            Some("Invalid PIN".into())
        },
    };
    write_frame(&mut stream, &resp)
        .await
        .map_err(|e| e.to_string())?;

    if !accepted {
        return Ok(());
    }

    write_frame(&mut stream, &local_hello)
        .await
        .map_err(|e| e.to_string())?;

    register_and_run_session(
        state,
        peer_id,
        peer_name,
        peer_platform,
        peer_monitors,
        stream,
        false,
    )
    .await
}

pub async fn connect_to_peer(
    state: SharedState,
    peer_id: String,
    pin: String,
) -> Result<(), String> {
    let discovered_peers = {
        let opt = state
            .lock()
            .ok()
            .and_then(|g| g.discovery.as_ref().map(|d| d.list_peers()));
        opt.unwrap_or_default()
    };

    let (host, port) = {
        let mut guard = state.lock().map_err(|e| e.to_string())?;
        guard.manually_disconnected.remove(&peer_id);
        let discovered = discovered_peers.into_iter().find(|p| p.device_id == peer_id);

        if let Some(peer) = discovered {
            (peer.host, peer.port)
        } else if let Some(kp) = guard.known_peers.get(&peer_id) {
            (kp.last_host.clone(), kp.last_port)
        } else {
            return Err("Peer not found on LAN".to_string());
        }
    };

    connect_by_address(state, host, port, pin).await
}

pub async fn connect_by_address(
    state: SharedState,
    host: String,
    port: u16,
    pin: String,
) -> Result<(), String> {
    let host_trimmed = host.trim().to_string();
    if host_trimmed.is_empty() {
        return Err("Host IP address is required".into());
    }

    let (local_id, local_name, local_w, local_h, local_monitors) = {
        let guard = state.lock().map_err(|e| e.to_string())?;
        (
            guard.device_id.clone(),
            guard.device_name.clone(),
            guard.local_bounds.width.round() as u32,
            guard.local_bounds.height.round() as u32,
            guard.local_monitors.clone(),
        )
    };

    let addr = format!("{host_trimmed}:{port}");
    let mut stream = tokio::time::timeout(Duration::from_secs(3), TcpStream::connect(&addr))
        .await
        .map_err(|_| format!("Connection timed out to {addr}"))?
        .map_err(|e| format!("Failed to connect to {addr}: {e}"))?;
    let _ = stream.set_nodelay(true);

    write_frame(
        &mut stream,
        &Frame::Hello {
            device_id: local_id.clone(),
            device_name: local_name.clone(),
            platform: PlatformKind::current(),
            protocol_version: PROTOCOL_VERSION,
            screen_width: local_w,
            screen_height: local_h,
            monitors: local_monitors,
        },
    )
    .await
    .map_err(|e| e.to_string())?;

    let pin_hash = hash_pin(&local_id, pin.trim());
    write_frame(
        &mut stream,
        &Frame::PairRequest {
            device_id: local_id,
            device_name: local_name,
            pin_hash,
        },
    )
    .await
    .map_err(|e| e.to_string())?;

    let resp = tokio::time::timeout(Duration::from_secs(4), read_frame(&mut stream))
        .await
        .map_err(|_| "Handshake timed out".to_string())?
        .map_err(|e| e.to_string())?;

    match resp {
        Frame::PairResponse { accepted: true, .. } => {}
        Frame::PairResponse {
            accepted: false,
            reason,
        } => return Err(reason.unwrap_or_else(|| "Pairing rejected (check PIN)".into())),
        _ => return Err("Unexpected response from peer".into()),
    }

    let peer_hello = tokio::time::timeout(Duration::from_secs(4), read_frame(&mut stream))
        .await
        .map_err(|_| "Timed out waiting for peer display info".to_string())?
        .map_err(|e| e.to_string())?;

    let (peer_id, peer_name, peer_platform, peer_monitors) = match peer_hello {
        Frame::Hello {
            device_id,
            device_name,
            platform,
            screen_width,
            screen_height,
            monitors,
            ..
        } => {
            let mons = if monitors.is_empty() {
                vec![MonitorInfo {
                    id: 1,
                    name: "Display 1".into(),
                    x: 0,
                    y: 0,
                    width: screen_width.max(1),
                    height: screen_height.max(1),
                    is_primary: true,
                }]
            } else {
                monitors
            };
            (device_id, device_name, platform, mons)
        }
        _ => return Err("Expected peer Hello after PairResponse".into()),
    };

    if let Ok(mut guard) = state.lock() {
        guard.pairing.record_outbound_pin(&pin);
        guard.pairing.trust_peer(&peer_id);
        guard.manually_disconnected.remove(&peer_id);
        guard.known_peers.insert(
            peer_id.clone(),
            KnownPeer {
                device_id: peer_id.clone(),
                device_name: peer_name.clone(),
                platform: peer_platform,
                last_host: host_trimmed,
                last_port: port,
                auto_connect: true,
                monitors: peer_monitors.clone(),
            },
        );
        guard.persist();
    }

    let state_bg = Arc::clone(&state);
    tauri::async_runtime::spawn(async move {
        let _ = register_and_run_session(
            state_bg,
            peer_id,
            peer_name,
            peer_platform,
            peer_monitors,
            stream,
            true,
        )
        .await;
    });

    Ok(())
}

async fn register_and_run_session(
    state: SharedState,
    peer_id: String,
    peer_name: String,
    peer_platform: PlatformKind,
    peer_monitors: Vec<MonitorInfo>,
    stream: TcpStream,
    is_initiator: bool,
) -> Result<(), String> {
    let (mut reader, mut writer) = stream.into_split();
    let (tx, mut rx) = mpsc::unbounded_channel::<Frame>();

    let (fast, clip_worker_tx) = {
        let mut guard = state.lock().map_err(|e| e.to_string())?;
        let (_, _peer_w, peer_h) = normalize_monitors(&peer_monitors);
        guard.sessions.insert(
            peer_id.clone(),
            PeerSession {
                tx: tx.clone(),
                platform: peer_platform,
                device_name: peer_name,
                monitors: peer_monitors,
            },
        );
        guard.sharing_enabled = true;
        if is_initiator && !guard.peer_positions.contains_key(&peer_id) {
            let default_pos = (
                guard.local_bounds.right().round(),
                (guard.local_bounds.y + (guard.local_bounds.height - peer_h) * 0.5).round(),
            );
            guard.peer_positions.insert(peer_id.clone(), default_pos);
            guard.persist();
        }
        sync_edge_nodes(&mut guard);
        if is_initiator {
            send_layout_sync(&guard, &peer_id);
        }
        (Arc::clone(&guard.fast), guard.clip_worker_tx.clone())
    };

    let _ = ensure_capture_started(Arc::clone(&state));

    // Zero-lag TCP writer with automatic MouseMoveDelta coalescing
    let write_handle = tauri::async_runtime::spawn(async move {
        let mut pending: Option<Frame> = None;
        loop {
            let first = match pending.take() {
                Some(f) => f,
                None => match rx.recv().await {
                    Some(f) => f,
                    None => break,
                },
            };

            let frame_to_send = match first {
                Frame::MouseMoveDelta { mut dx, mut dy } => {
                    while let Ok(next) = rx.try_recv() {
                        match next {
                            Frame::MouseMoveDelta { dx: ndx, dy: ndy } => {
                                dx += ndx;
                                dy += ndy;
                            }
                            other => {
                                pending = Some(other);
                                break;
                            }
                        }
                    }
                    Frame::MouseMoveDelta { dx, dy }
                }
                other => other,
            };

            if write_frame(&mut writer, &frame_to_send).await.is_err() {
                break;
            }
        }
    });

    let tx_hb = tx.clone();
    let hb_handle = tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(500));
        loop {
            interval.tick().await;
            let now_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            if tx_hb.send(Frame::Heartbeat { timestamp_ms: now_ms }).is_err() {
                break;
            }
        }
    });

    let backend = create_backend();
    let mut remote_cursor: (f32, f32) = (100.0, 100.0);
    let mut entry_edge: Option<Edge> = None;
    let mut entered_at: Option<Instant> = None;

    // Receiver-side cached geometry so 1000Hz MouseMoveDelta needs ZERO mutex locks
    let mut cached_epoch: u64 = 0;
    let mut cached_bounds = ScreenBounds {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    };
    let mut cached_monitors: Vec<ScreenBounds> = vec![cached_bounds];
    let mut cached_peer_node: Option<ScreenNode> = None;

    let refresh_cache = |state: &SharedState,
                         peer_id: &str,
                         cached_epoch: &mut u64,
                         cached_bounds: &mut ScreenBounds,
                         cached_monitors: &mut Vec<ScreenBounds>,
                         cached_peer_node: &mut Option<ScreenNode>| {
        if let Ok(guard) = state.lock() {
            *cached_bounds = guard.local_bounds;
            *cached_monitors = guard.local_monitor_bounds();
            *cached_peer_node = build_connected_remote_nodes(&guard)
                .into_iter()
                .find(|n| n.device_id == peer_id);
            *cached_epoch = guard.fast.layout_epoch.load(Ordering::Relaxed);
        }
    };

    refresh_cache(
        &state,
        &peer_id,
        &mut cached_epoch,
        &mut cached_bounds,
        &mut cached_monitors,
        &mut cached_peer_node,
    );

    while let Ok(frame) = read_frame(&mut reader).await {
        match frame {
            Frame::Heartbeat { .. } => {
                fast.record_heartbeat();
            }
            Frame::EnterScreen { from_edge, ratio } => {
                fast.receiving_remote.store(true, Ordering::Relaxed);
                if let Ok(mut guard) = state.lock() {
                    guard.receiving_remote = true;
                }
                refresh_cache(
                    &state,
                    &peer_id,
                    &mut cached_epoch,
                    &mut cached_bounds,
                    &mut cached_monitors,
                    &mut cached_peer_node,
                );
                let raw_entry = cached_bounds.entry_point(from_edge, ratio);
                remote_cursor =
                    clamp_point_in_monitors(&cached_monitors, raw_entry.0, raw_entry.1);
                entry_edge = Some(from_edge);
                entered_at = Some(Instant::now());
                let _ = backend.set_cursor_locked(false);
                let _ = backend.inject_mouse_move(remote_cursor.0, remote_cursor.1);
            }
            Frame::MouseMoveDelta { dx, dy } => {
                let current_epoch = fast.layout_epoch.load(Ordering::Relaxed);
                if current_epoch != cached_epoch {
                    refresh_cache(
                        &state,
                        &peer_id,
                        &mut cached_epoch,
                        &mut cached_bounds,
                        &mut cached_monitors,
                        &mut cached_peer_node,
                    );
                }

                let nx = remote_cursor.0 + dx;
                let ny = remote_cursor.1 + dy;

                let cooldown_elapsed = entered_at
                    .map(|t| t.elapsed() >= Duration::from_millis(200))
                    .unwrap_or(true);

                let return_hit = if cooldown_elapsed {
                    check_return_to_peer(
                        &cached_monitors,
                        cached_peer_node.as_ref(),
                        remote_cursor,
                        (nx, ny),
                        entry_edge,
                        cached_bounds,
                    )
                } else {
                    None
                };

                if let Some((edge, ratio)) = return_hit {
                    entry_edge = None;
                    entered_at = None;
                    fast.receiving_remote.store(false, Ordering::Relaxed);
                    if let Ok(mut guard) = state.lock() {
                        guard.receiving_remote = false;
                    }
                    let _ = clip_worker_tx.send(tx.clone());
                    let _ = tx.send(Frame::LeaveScreen {
                        to_edge: edge,
                        ratio,
                    });
                } else {
                    remote_cursor = clamp_point_in_monitors(&cached_monitors, nx, ny);
                    let _ = backend.inject_mouse_move(remote_cursor.0, remote_cursor.1);
                }
            }
            Frame::MouseButton { button, pressed } => {
                let _ = backend.inject_mouse_button(button, pressed);
            }
            Frame::MouseWheel { dx, dy } => {
                let _ = backend.inject_mouse_wheel(dx, dy);
            }
            Frame::KeyEvent {
                keycode, pressed, ..
            } => {
                let swap = fast.swap_cmd_ctrl.load(Ordering::Relaxed);
                let mapped =
                    translate_keycode(keycode, peer_platform, PlatformKind::current(), swap);
                let _ = backend.inject_key(mapped, pressed);
            }
            Frame::LeaveScreen { to_edge, ratio } => {
                fast.return_to_local();
                let current_epoch = fast.layout_epoch.load(Ordering::Relaxed);
                if current_epoch != cached_epoch {
                    refresh_cache(
                        &state,
                        &peer_id,
                        &mut cached_epoch,
                        &mut cached_bounds,
                        &mut cached_monitors,
                        &mut cached_peer_node,
                    );
                }
                let raw = cached_bounds.entry_point(to_edge.opposite(), ratio);
                let (rx_pos, ry_pos) = clamp_point_in_monitors(&cached_monitors, raw.0, raw.1);
                let _ = backend.set_cursor_locked(false);
                let _ = backend.warp_cursor(rx_pos, ry_pos);
            }
            Frame::LayoutSync { dx, dy } => {
                if let Ok(mut guard) = state.lock() {
                    let local_mons = guard.local_monitor_bounds();
                    guard.local_bounds = union_bounds(&local_mons);
                    let mirrored = apply_layout_sync_delta(
                        (guard.local_bounds.x, guard.local_bounds.y),
                        dx,
                        dy,
                    );
                    guard.peer_positions.insert(peer_id.clone(), mirrored);
                    sync_edge_nodes(&mut guard);
                    guard.persist();
                }
                refresh_cache(
                    &state,
                    &peer_id,
                    &mut cached_epoch,
                    &mut cached_bounds,
                    &mut cached_monitors,
                    &mut cached_peer_node,
                );
            }
            Frame::ClipboardText { text, sha256 }
                if fast.sync_clipboard.load(Ordering::Relaxed) =>
            {
                if let Ok(mut guard) = state.lock() {
                    guard.last_clipboard_hash = Some(sha256);
                }
                std::thread::spawn(move || {
                    let _ = ClipboardBridge::set_text(&text);
                });
            }
            _ => {}
        }
    }

    hb_handle.abort();
    write_handle.abort();

    if let Ok(mut guard) = state.lock() {
        let is_same = guard
            .sessions
            .get(&peer_id)
            .map(|s| s.tx.same_channel(&tx))
            .unwrap_or(false);
        if is_same {
            guard.sessions.remove(&peer_id);
            guard.receiving_remote = false;
            if let Ok(mut routing) = guard.fast.routing.lock() {
                if matches!(
                    routing.edge_sm.owner(),
                    ControlOwner::Remote { peer_id: active, .. } if active == &peer_id
                ) {
                    routing.edge_sm.return_to_local();
                    let _ = backend.set_cursor_locked(false);
                }
            }
            sync_edge_nodes(&mut guard);
        }
    }

    Ok(())
}
