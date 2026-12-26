mod config;
mod session;

use config::{fallback_config_path, load_config, KnownPeer};
use pliw_hop_core::{
    normalize_monitors, snap_to_anchor_multi, union_bounds, DiscoveredPeer, DiscoveryService,
    PairingState, ScreenBounds, ScreenNode, DEFAULT_PORT,
};
use pliw_hop_platform::{create_backend, DisplayRect, PermissionStatus};
use pliw_hop_protocol::{MonitorInfo, PlatformKind};
use serde::{Deserialize, Serialize};
use session::{
    build_connected_remote_nodes, connect_by_address, connect_to_peer, ensure_capture_started,
    send_layout_sync, spawn_auto_reconnect_loop, spawn_clipboard_worker, spawn_tcp_server,
    sync_edge_nodes, trigger_test_hop, AppState, FastInputState, SharedState,
};
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton as TrayMouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, State, WindowEvent};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSnapshot {
    pub device_id: String,
    pub device_name: String,
    pub platform: PlatformKind,
    pub port: u16,
    pub sharing_enabled: bool,
    pub swap_cmd_ctrl: bool,
    pub sync_clipboard: bool,
    pub pairing_pin: String,
    pub require_pin: bool,
    pub last_connected_pin: Option<String>,
    pub permissions: PermissionStatus,
    pub capture_active: bool,
    pub capture_error: Option<String>,
    pub control_owner: String,
    pub primary_display: Option<DisplayRect>,
    pub local_monitors: Vec<MonitorInfo>,
    pub discovered_peers: Vec<DiscoveredPeer>,
    pub known_peers: Vec<KnownPeer>,
    pub trusted_peer_ids: Vec<String>,
    pub connected_peer_ids: Vec<String>,
    pub screens: Vec<ScreenNode>,
}

fn build_all_screens(guard: &AppState) -> Vec<ScreenNode> {
    let (norm_local, local_w, local_h) = normalize_monitors(&guard.local_monitors);
    let local_node = ScreenNode {
        device_id: guard.device_id.clone(),
        device_name: guard.device_name.clone(),
        platform: PlatformKind::current(),
        is_local: true,
        x: guard.local_bounds.x,
        y: guard.local_bounds.y,
        width: local_w,
        height: local_h,
        monitors: norm_local,
    };

    let mut screens = vec![local_node];
    screens.extend(build_connected_remote_nodes(guard));
    screens
}

#[tauri::command]
fn get_snapshot(state: State<'_, SharedState>) -> Result<AppSnapshot, String> {
    // Query OS displays & permissions OUTSIDE AppState mutex so nothing ever blocks input/network
    let backend = create_backend();
    let permissions = backend.check_permissions();
    let local_monitors = backend.list_displays().unwrap_or_else(|_| {
        vec![MonitorInfo {
            id: 1,
            name: "Display 1".into(),
            x: 0,
            y: 0,
            width: 1440,
            height: 900,
            is_primary: true,
        }]
    });

    let mut guard = state.lock().map_err(|e| e.to_string())?;
    if guard.local_monitors != local_monitors {
        guard.local_monitors = local_monitors.clone();
        sync_edge_nodes(&mut guard);
    }

    let primary_display = Some(DisplayRect {
        x: guard.local_bounds.x,
        y: guard.local_bounds.y,
        width: guard.local_bounds.width,
        height: guard.local_bounds.height,
    });

    let discovered_peers = guard
        .discovery
        .as_ref()
        .map(|d| d.list_peers())
        .unwrap_or_default();
    let mut known_peers: Vec<KnownPeer> = guard.known_peers.values().cloned().collect();
    known_peers.sort_by(|a, b| a.device_name.cmp(&b.device_name));

    let trusted_peer_ids: Vec<String> = guard.pairing.trusted_peers.iter().cloned().collect();
    let connected_peer_ids: Vec<String> = guard.sessions.keys().cloned().collect();
    let screens = build_all_screens(&guard);
    let control_owner = guard.fast.owner_label();

    Ok(AppSnapshot {
        device_id: guard.device_id.clone(),
        device_name: guard.device_name.clone(),
        platform: PlatformKind::current(),
        port: guard.port,
        sharing_enabled: guard.sharing_enabled,
        swap_cmd_ctrl: guard.swap_cmd_ctrl,
        sync_clipboard: guard.sync_clipboard,
        pairing_pin: guard.pairing.active_pin.clone(),
        require_pin: guard.pairing.require_pin,
        last_connected_pin: guard.pairing.last_connected_pin.clone(),
        permissions,
        capture_active: guard.capture_started,
        capture_error: guard.capture_error.clone(),
        control_owner,
        primary_display,
        local_monitors,
        discovered_peers,
        known_peers,
        trusted_peer_ids,
        connected_peer_ids,
        screens,
    })
}

#[tauri::command]
fn request_permissions(state: State<'_, SharedState>) -> Result<PermissionStatus, String> {
    let backend = create_backend();
    let status = backend.request_permissions();
    if status.accessibility_granted {
        let _ = ensure_capture_started(Arc::clone(state.inner()));
    }
    Ok(status)
}

#[tauri::command]
fn toggle_sharing(state: State<'_, SharedState>, enabled: bool) -> Result<bool, String> {
    {
        let mut guard = state.lock().map_err(|e| e.to_string())?;
        guard.sharing_enabled = enabled;
        if !enabled {
            guard.fast.return_to_local();
            let backend = create_backend();
            let _ = backend.set_cursor_locked(false);
        }
        sync_edge_nodes(&mut guard);
    }
    if enabled {
        ensure_capture_started(Arc::clone(state.inner()))?;
    }
    Ok(enabled)
}

#[tauri::command]
fn set_swap_cmd_ctrl(state: State<'_, SharedState>, swap: bool) -> Result<bool, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    guard.swap_cmd_ctrl = swap;
    guard.fast.swap_cmd_ctrl.store(swap, Ordering::Relaxed);
    guard.persist();
    Ok(guard.swap_cmd_ctrl)
}

#[tauri::command]
fn set_sync_clipboard(state: State<'_, SharedState>, enabled: bool) -> Result<bool, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    guard.sync_clipboard = enabled;
    guard.fast.sync_clipboard.store(enabled, Ordering::Relaxed);
    guard.persist();
    Ok(guard.sync_clipboard)
}

#[tauri::command]
fn rotate_pin(state: State<'_, SharedState>) -> Result<String, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    let pin = guard.pairing.rotate_pin().to_string();
    guard.persist();
    Ok(pin)
}

#[tauri::command]
fn set_custom_pin(state: State<'_, SharedState>, pin: String) -> Result<String, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    let saved = guard
        .pairing
        .set_custom_pin(pin)
        .map(|s| s.to_string())
        .map_err(|e| e.to_string())?;
    guard.persist();
    Ok(saved)
}

#[tauri::command]
fn set_require_pin(state: State<'_, SharedState>, require: bool) -> Result<bool, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    guard.pairing.set_require_pin(require);
    guard.persist();
    Ok(guard.pairing.require_pin)
}

#[tauri::command]
async fn connect_peer(
    state: State<'_, SharedState>,
    device_id: String,
    pin: String,
) -> Result<(), String> {
    connect_to_peer(Arc::clone(state.inner()), device_id, pin).await
}

#[tauri::command]
async fn connect_manual(
    state: State<'_, SharedState>,
    host: String,
    port: u16,
    pin: String,
) -> Result<(), String> {
    connect_by_address(Arc::clone(state.inner()), host, port, pin).await
}

#[tauri::command]
fn disconnect_peer(state: State<'_, SharedState>, device_id: String) -> Result<(), String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    guard.manually_disconnected.insert(device_id.clone());
    guard.sessions.remove(&device_id);
    guard.fast.return_to_local();
    guard.receiving_remote = false;
    sync_edge_nodes(&mut guard);
    let backend = create_backend();
    let _ = backend.set_cursor_locked(false);
    Ok(())
}

#[tauri::command]
fn forget_peer(state: State<'_, SharedState>, device_id: String) -> Result<(), String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    guard.manually_disconnected.insert(device_id.clone());
    guard.sessions.remove(&device_id);
    guard.known_peers.remove(&device_id);
    guard.peer_positions.remove(&device_id);
    guard.pairing.untrust_peer(&device_id);
    guard.fast.return_to_local();
    guard.receiving_remote = false;
    sync_edge_nodes(&mut guard);
    guard.persist();
    let backend = create_backend();
    let _ = backend.set_cursor_locked(false);
    Ok(())
}

#[tauri::command]
fn set_auto_connect(
    state: State<'_, SharedState>,
    device_id: String,
    enabled: bool,
) -> Result<bool, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    if let Some(kp) = guard.known_peers.get_mut(&device_id) {
        kp.auto_connect = enabled;
        if enabled {
            guard.manually_disconnected.remove(&device_id);
        }
        guard.persist();
        Ok(enabled)
    } else {
        Err("Device not found in remembered list".into())
    }
}

#[tauri::command]
fn test_hop(state: State<'_, SharedState>, device_id: String) -> Result<(), String> {
    trigger_test_hop(Arc::clone(state.inner()), device_id)
}

#[tauri::command]
fn set_screen_position(
    state: State<'_, SharedState>,
    device_id: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) -> Result<(f32, f32), String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    let anchor_monitors = guard.local_monitor_bounds();
    let moving_group = ScreenBounds {
        x,
        y,
        width,
        height,
    };

    let moving_monitors: Vec<ScreenBounds> = guard
        .sessions
        .get(&device_id)
        .filter(|s| !s.monitors.is_empty())
        .map(|s| {
            let (norm, _, _) = normalize_monitors(&s.monitors);
            norm.into_iter()
                .map(|m| ScreenBounds {
                    x: x + m.x as f32,
                    y: y + m.y as f32,
                    width: m.width as f32,
                    height: m.height as f32,
                })
                .collect()
        })
        .unwrap_or_else(|| vec![moving_group]);

    let snapped = snap_to_anchor_multi(&moving_group, &moving_monitors, &anchor_monitors);
    guard.peer_positions.insert(device_id.clone(), snapped);
    sync_edge_nodes(&mut guard);
    guard.persist();
    send_layout_sync(&guard, &device_id);
    Ok(snapped)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt::try_init();

    let config_path = fallback_config_path();
    let cfg = load_config(&config_path);

    let device_id = cfg.device_id.clone();
    let device_name = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| match PlatformKind::current() {
            PlatformKind::MacOS => "Pliw Mac".to_string(),
            PlatformKind::Windows => "Pliw PC".to_string(),
        });

    let backend = create_backend();
    let perms = backend.check_permissions();
    if !perms.accessibility_granted || !perms.input_monitoring_granted {
        let _ = backend.request_permissions();
    }

    let local_monitors = backend.list_displays().unwrap_or_else(|_| {
        vec![MonitorInfo {
            id: 1,
            name: "Display 1".into(),
            x: 0,
            y: 0,
            width: 1440,
            height: 900,
            is_primary: true,
        }]
    });
    let local_monitor_bounds: Vec<ScreenBounds> = local_monitors
        .iter()
        .map(|m| ScreenBounds {
            x: m.x as f32,
            y: m.y as f32,
            width: m.width as f32,
            height: m.height as f32,
        })
        .collect();
    let local_bounds = union_bounds(&local_monitor_bounds);

    let discovery = DiscoveryService::start(
        device_id.clone(),
        device_name.clone(),
        PlatformKind::current(),
        DEFAULT_PORT,
        local_bounds.width.round() as u32,
        local_bounds.height.round() as u32,
        &local_monitors,
    )
    .ok();

    let trusted_peers: HashSet<String> = cfg.trusted_peers.into_iter().collect();
    let pairing = PairingState {
        active_pin: cfg.active_pin,
        require_pin: cfg.require_pin,
        last_connected_pin: cfg.last_connected_pin,
        trusted_peers,
    };

    let fast = Arc::new(FastInputState::new(
        local_bounds,
        local_monitor_bounds,
        cfg.swap_cmd_ctrl,
        cfg.sync_clipboard,
    ));
    let clip_worker_tx = spawn_clipboard_worker(Arc::clone(&fast));

    let shared_state: SharedState = Arc::new(Mutex::new(AppState {
        config_path,
        device_id,
        device_name,
        port: DEFAULT_PORT,
        sharing_enabled: false,
        swap_cmd_ctrl: cfg.swap_cmd_ctrl,
        sync_clipboard: cfg.sync_clipboard,
        last_clipboard_hash: None,
        pairing,
        peer_positions: cfg.peer_positions,
        known_peers: cfg.known_peers,
        manually_disconnected: HashSet::new(),
        discovery,
        sessions: std::collections::HashMap::new(),
        fast,
        clip_worker_tx,
        local_bounds,
        local_monitors,
        capture_started: false,
        capture_error: None,
        receiving_remote: false,
    }));

    let server_state = Arc::clone(&shared_state);
    let reconnect_state = Arc::clone(&shared_state);

    tauri::Builder::default()
        .manage(shared_state)
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .setup(move |app| {
            spawn_tcp_server(server_state);
            spawn_auto_reconnect_loop(reconnect_state);

            let show_item = MenuItem::with_id(app, "show", "Show Pliw Hop", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            let _tray = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("Pliw Hop")
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: TrayMouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(window) = tray.app_handle().get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                })
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "quit" => {
                        let backend = create_backend();
                        let _ = backend.set_cursor_locked(false);
                        app.exit(0);
                    }
                    _ => {}
                })
                .build(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            request_permissions,
            toggle_sharing,
            set_swap_cmd_ctrl,
            set_sync_clipboard,
            rotate_pin,
            set_custom_pin,
            set_require_pin,
            connect_peer,
            connect_manual,
            disconnect_peer,
            forget_peer,
            set_auto_connect,
            test_hop,
            set_screen_position,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Pliw Hop");
}
