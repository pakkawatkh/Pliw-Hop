mod session;

use pliw_hop_core::{
    snap_to_anchor, ControlOwner, DiscoveredPeer, DiscoveryService, EdgeStateMachine, PairingState,
    ScreenBounds, ScreenNode, DEFAULT_PORT,
};
use pliw_hop_platform::{create_backend, DisplayRect, PermissionStatus};
use pliw_hop_protocol::PlatformKind;
use serde::{Deserialize, Serialize};
use session::{
    connect_to_peer, ensure_capture_started, spawn_tcp_server, sync_edge_nodes, trigger_test_hop,
    AppState, SharedState,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Manager, State};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSnapshot {
    pub device_id: String,
    pub device_name: String,
    pub platform: PlatformKind,
    pub port: u16,
    pub sharing_enabled: bool,
    pub swap_cmd_ctrl: bool,
    pub pairing_pin: String,
    pub require_pin: bool,
    pub last_connected_pin: Option<String>,
    pub permissions: PermissionStatus,
    pub capture_active: bool,
    pub capture_error: Option<String>,
    pub control_owner: String,
    pub primary_display: Option<DisplayRect>,
    pub discovered_peers: Vec<DiscoveredPeer>,
    pub connected_peer_ids: Vec<String>,
    pub screens: Vec<ScreenNode>,
}

fn build_screens(
    guard: &AppState,
    local_display: DisplayRect,
    peers: &[DiscoveredPeer],
) -> Vec<ScreenNode> {
    let mut screens = Vec::with_capacity(1 + peers.len());
    screens.push(ScreenNode {
        device_id: guard.device_id.clone(),
        device_name: guard.device_name.clone(),
        platform: PlatformKind::current(),
        is_local: true,
        x: local_display.x,
        y: local_display.y,
        width: local_display.width,
        height: local_display.height,
    });

    let mut next_x = local_display.x + local_display.width;
    for peer in peers {
        if !guard.sessions.contains_key(&peer.device_id) {
            continue;
        }
        let w = peer.screen_width as f32;
        let h = peer.screen_height as f32;
        let (x, y) = guard
            .peer_positions
            .get(&peer.device_id)
            .copied()
            .unwrap_or_else(|| {
                let pos = (next_x, local_display.y + (local_display.height - h) * 0.5);
                next_x += w;
                (pos.0.round(), pos.1.round())
            });
        screens.push(ScreenNode {
            device_id: peer.device_id.clone(),
            device_name: peer.device_name.clone(),
            platform: peer.platform,
            is_local: false,
            x,
            y,
            width: w,
            height: h,
        });
    }

    screens
}

#[tauri::command]
fn get_snapshot(state: State<'_, SharedState>) -> Result<AppSnapshot, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    let backend = create_backend();
    let permissions = backend.check_permissions();
    let primary_display = backend.primary_display().ok();
    let local_rect = primary_display.unwrap_or(DisplayRect {
        x: 0.0,
        y: 0.0,
        width: 1440.0,
        height: 900.0,
    });
    let local_bounds = ScreenBounds {
        x: local_rect.x,
        y: local_rect.y,
        width: local_rect.width,
        height: local_rect.height,
    };
    guard.local_bounds = local_bounds;
    guard.edge_sm.set_local_bounds(local_bounds);
    sync_edge_nodes(&mut guard);

    let discovered_peers = guard
        .discovery
        .as_ref()
        .map(|d| d.list_peers())
        .unwrap_or_default();
    let connected_peer_ids: Vec<String> = guard.sessions.keys().cloned().collect();
    let screens = build_screens(&guard, local_rect, &discovered_peers);
    let control_owner = match guard.edge_sm.owner() {
        ControlOwner::Local => "local".to_string(),
        ControlOwner::Remote { peer_id, .. } => format!("remote:{peer_id}"),
    };

    Ok(AppSnapshot {
        device_id: guard.device_id.clone(),
        device_name: guard.device_name.clone(),
        platform: PlatformKind::current(),
        port: guard.port,
        sharing_enabled: guard.sharing_enabled,
        swap_cmd_ctrl: guard.swap_cmd_ctrl,
        pairing_pin: guard.pairing.active_pin.clone(),
        require_pin: guard.pairing.require_pin,
        last_connected_pin: guard.pairing.last_connected_pin.clone(),
        permissions,
        capture_active: guard.capture_started,
        capture_error: guard.capture_error.clone(),
        control_owner,
        primary_display,
        discovered_peers,
        connected_peer_ids,
        screens,
    })
}

#[tauri::command]
fn request_permissions(state: State<'_, SharedState>) -> Result<PermissionStatus, String> {
    let backend = create_backend();
    let status = backend.request_permissions();
    if status.accessibility_granted && status.input_monitoring_granted {
        let _ = ensure_capture_started(Arc::clone(state.inner()));
    }
    Ok(status)
}

#[tauri::command]
fn toggle_sharing(state: State<'_, SharedState>, enabled: bool) -> Result<bool, String> {
    {
        let mut guard = state.lock().map_err(|e| e.to_string())?;
        guard.sharing_enabled = enabled;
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
    Ok(guard.swap_cmd_ctrl)
}

#[tauri::command]
fn rotate_pin(state: State<'_, SharedState>) -> Result<String, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    Ok(guard.pairing.rotate_pin().to_string())
}

#[tauri::command]
fn set_custom_pin(state: State<'_, SharedState>, pin: String) -> Result<String, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    guard
        .pairing
        .set_custom_pin(pin)
        .map(|s| s.to_string())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_require_pin(state: State<'_, SharedState>, require: bool) -> Result<bool, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    guard.pairing.set_require_pin(require);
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
fn disconnect_peer(state: State<'_, SharedState>, device_id: String) -> Result<(), String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    guard.sessions.remove(&device_id);
    guard.edge_sm.return_to_local();
    let backend = create_backend();
    let _ = backend.set_cursor_locked(false);
    Ok(())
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
    let anchor = guard.local_bounds;
    let moving = ScreenBounds {
        x,
        y,
        width,
        height,
    };
    let snapped = snap_to_anchor(&moving, &anchor);
    guard.peer_positions.insert(device_id, snapped);
    sync_edge_nodes(&mut guard);
    Ok(snapped)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt::try_init();

    let device_id = format!("pliw-hop-{}", std::process::id());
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

    let local_display = backend.primary_display().unwrap_or(DisplayRect {
        x: 0.0,
        y: 0.0,
        width: 1440.0,
        height: 900.0,
    });
    let local_bounds = ScreenBounds {
        x: local_display.x,
        y: local_display.y,
        width: local_display.width,
        height: local_display.height,
    };

    let discovery = DiscoveryService::start(
        device_id.clone(),
        device_name.clone(),
        PlatformKind::current(),
        DEFAULT_PORT,
        local_display.width.round() as u32,
        local_display.height.round() as u32,
    )
    .ok();

    let shared_state: SharedState = Arc::new(Mutex::new(AppState {
        device_id,
        device_name,
        port: DEFAULT_PORT,
        sharing_enabled: false,
        swap_cmd_ctrl: true,
        pairing: PairingState::new(),
        peer_positions: HashMap::new(),
        discovery,
        sessions: HashMap::new(),
        edge_sm: EdgeStateMachine::new(local_bounds),
        local_bounds,
        capture_started: false,
        capture_error: None,
    }));

    let server_state = Arc::clone(&shared_state);

    tauri::Builder::default()
        .manage(shared_state)
        .setup(move |app| {
            spawn_tcp_server(server_state);

            let show_item = MenuItem::with_id(app, "show", "Show Pliw Hop", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            let _tray = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("Pliw Hop")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "quit" => {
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
            rotate_pin,
            set_custom_pin,
            set_require_pin,
            connect_peer,
            disconnect_peer,
            test_hop,
            set_screen_position,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Pliw Hop");
}
