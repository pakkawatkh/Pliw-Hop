use pliw_hop_core::{DiscoveredPeer, DiscoveryService, PairingState, PeerPlacement, DEFAULT_PORT};
use pliw_hop_platform::{create_backend, DisplayRect, PermissionStatus};
use pliw_hop_protocol::{Edge, PlatformKind};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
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
    pub permissions: PermissionStatus,
    pub primary_display: Option<DisplayRect>,
    pub discovered_peers: Vec<DiscoveredPeer>,
    pub placements: Vec<PeerPlacement>,
}

struct AppState {
    device_id: String,
    device_name: String,
    port: u16,
    sharing_enabled: bool,
    swap_cmd_ctrl: bool,
    pairing: PairingState,
    placements: HashMap<Edge, String>,
    discovery: Option<DiscoveryService>,
}

#[tauri::command]
fn get_snapshot(state: State<'_, Mutex<AppState>>) -> Result<AppSnapshot, String> {
    let guard = state.lock().map_err(|e| e.to_string())?;
    let backend = create_backend();
    let permissions = backend.check_permissions();
    let primary_display = backend.primary_display().ok();
    let discovered_peers = guard
        .discovery
        .as_ref()
        .map(|d| d.list_peers())
        .unwrap_or_default();
    let placements = guard
        .placements
        .iter()
        .map(|(edge, peer_id)| PeerPlacement {
            peer_id: peer_id.clone(),
            edge: *edge,
        })
        .collect();

    Ok(AppSnapshot {
        device_id: guard.device_id.clone(),
        device_name: guard.device_name.clone(),
        platform: PlatformKind::current(),
        port: guard.port,
        sharing_enabled: guard.sharing_enabled,
        swap_cmd_ctrl: guard.swap_cmd_ctrl,
        pairing_pin: guard.pairing.active_pin.clone(),
        permissions,
        primary_display,
        discovered_peers,
        placements,
    })
}

#[tauri::command]
fn toggle_sharing(state: State<'_, Mutex<AppState>>, enabled: bool) -> Result<bool, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    guard.sharing_enabled = enabled;
    Ok(guard.sharing_enabled)
}

#[tauri::command]
fn set_swap_cmd_ctrl(state: State<'_, Mutex<AppState>>, swap: bool) -> Result<bool, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    guard.swap_cmd_ctrl = swap;
    Ok(guard.swap_cmd_ctrl)
}

#[tauri::command]
fn rotate_pin(state: State<'_, Mutex<AppState>>) -> Result<String, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    Ok(guard.pairing.rotate_pin().to_string())
}

#[tauri::command]
fn set_peer_placement(
    state: State<'_, Mutex<AppState>>,
    edge: Edge,
    peer_id: Option<String>,
) -> Result<(), String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    match peer_id {
        Some(id) if !id.is_empty() => {
            guard.placements.insert(edge, id);
        }
        _ => {
            guard.placements.remove(&edge);
        }
    }
    Ok(())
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

    let discovery = DiscoveryService::start(
        device_id.clone(),
        device_name.clone(),
        PlatformKind::current(),
        DEFAULT_PORT,
    )
    .ok();

    let app_state = AppState {
        device_id,
        device_name,
        port: DEFAULT_PORT,
        sharing_enabled: false,
        swap_cmd_ctrl: true,
        pairing: PairingState::new(),
        placements: HashMap::new(),
        discovery,
    };

    tauri::Builder::default()
        .manage(Mutex::new(app_state))
        .setup(|app| {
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
            toggle_sharing,
            set_swap_cmd_ctrl,
            rotate_pin,
            set_peer_placement,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Pliw Hop");
}
