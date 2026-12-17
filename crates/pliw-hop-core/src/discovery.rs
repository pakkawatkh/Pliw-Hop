use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use pliw_hop_protocol::PlatformKind;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use thiserror::Error;

pub const SERVICE_TYPE: &str = "_pliwhop._tcp.local.";

#[derive(Debug, Error)]
pub enum DiscoveryError {
    #[error("mDNS daemon error: {0}")]
    Mdns(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiscoveredPeer {
    pub device_id: String,
    pub device_name: String,
    pub platform: PlatformKind,
    pub host: String,
    pub port: u16,
    pub screen_width: u32,
    pub screen_height: u32,
}

pub struct DiscoveryService {
    daemon: ServiceDaemon,
    peers: Arc<Mutex<HashMap<String, DiscoveredPeer>>>,
    local_device_id: String,
}

impl DiscoveryService {
    pub fn start(
        device_id: String,
        device_name: String,
        platform: PlatformKind,
        port: u16,
        screen_width: u32,
        screen_height: u32,
    ) -> Result<Self, DiscoveryError> {
        let daemon = ServiceDaemon::new().map_err(|e| DiscoveryError::Mdns(e.to_string()))?;

        let platform_str = match platform {
            PlatformKind::MacOS => "macos",
            PlatformKind::Windows => "windows",
        };
        let mut properties = HashMap::new();
        properties.insert("id".to_string(), device_id.clone());
        properties.insert("name".to_string(), device_name.clone());
        properties.insert("os".to_string(), platform_str.to_string());
        properties.insert("w".to_string(), screen_width.to_string());
        properties.insert("h".to_string(), screen_height.to_string());

        let host_label = format!("{}.local.", device_id.replace('-', ""));
        let service_info = ServiceInfo::new(
            SERVICE_TYPE,
            &device_name,
            &host_label,
            "",
            port,
            Some(properties),
        )
        .map_err(|e| DiscoveryError::Mdns(e.to_string()))?
        .enable_addr_auto();

        daemon
            .register(service_info)
            .map_err(|e| DiscoveryError::Mdns(e.to_string()))?;

        let receiver = daemon
            .browse(SERVICE_TYPE)
            .map_err(|e| DiscoveryError::Mdns(e.to_string()))?;

        let peers: Arc<Mutex<HashMap<String, DiscoveredPeer>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let peers_bg = Arc::clone(&peers);
        let local_id = device_id.clone();

        std::thread::spawn(move || {
            while let Ok(event) = receiver.recv() {
                match event {
                    ServiceEvent::ServiceResolved(info) => {
                        let id = info
                            .get_property_val_str("id")
                            .unwrap_or_default()
                            .to_string();
                        if id.is_empty() || id == local_id {
                            continue;
                        }
                        let name = info
                            .get_property_val_str("name")
                            .unwrap_or_else(|| info.get_fullname())
                            .to_string();
                        let os = match info.get_property_val_str("os") {
                            Some("windows") => PlatformKind::Windows,
                            _ => PlatformKind::MacOS,
                        };
                        let screen_width = info
                            .get_property_val_str("w")
                            .and_then(|s| s.parse::<u32>().ok())
                            .filter(|&v| v > 0)
                            .unwrap_or(1920);
                        let screen_height = info
                            .get_property_val_str("h")
                            .and_then(|s| s.parse::<u32>().ok())
                            .filter(|&v| v > 0)
                            .unwrap_or(1080);
                        let host = info
                            .get_addresses()
                            .iter()
                            .find(|ip| ip.is_ipv4())
                            .or_else(|| info.get_addresses().iter().next())
                            .map(|ip| ip.to_string())
                            .unwrap_or_default();
                        if host.is_empty() {
                            continue;
                        }
                        let peer = DiscoveredPeer {
                            device_id: id.clone(),
                            device_name: name,
                            platform: os,
                            host,
                            port: info.get_port(),
                            screen_width,
                            screen_height,
                        };
                        if let Ok(mut guard) = peers_bg.lock() {
                            guard.insert(id, peer);
                        }
                    }
                    ServiceEvent::ServiceRemoved(_, fullname) => {
                        if let Ok(mut guard) = peers_bg.lock() {
                            guard.retain(|_, p| !fullname.starts_with(&p.device_name));
                        }
                    }
                    _ => {}
                }
            }
        });

        Ok(Self {
            daemon,
            peers,
            local_device_id: device_id,
        })
    }

    pub fn list_peers(&self) -> Vec<DiscoveredPeer> {
        self.peers
            .lock()
            .map(|g| g.values().cloned().collect())
            .unwrap_or_default()
    }

    pub fn local_device_id(&self) -> &str {
        &self.local_device_id
    }

    pub fn shutdown(self) {
        let _ = self.daemon.shutdown();
    }
}
