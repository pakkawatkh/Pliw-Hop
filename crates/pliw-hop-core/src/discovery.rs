use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use pliw_hop_protocol::{MonitorInfo, PlatformKind};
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
    pub monitors: Vec<MonitorInfo>,
}

pub fn encode_monitors_txt(monitors: &[MonitorInfo]) -> String {
    monitors
        .iter()
        .map(|m| {
            format!(
                "{},{},{},{},{}",
                m.x,
                m.y,
                m.width,
                m.height,
                u8::from(m.is_primary)
            )
        })
        .collect::<Vec<_>>()
        .join(";")
}

pub fn decode_monitors_txt(raw: Option<&str>, fallback_w: u32, fallback_h: u32) -> Vec<MonitorInfo> {
    let mut out = Vec::new();
    if let Some(txt) = raw {
        for (idx, part) in txt.split(';').enumerate() {
            let fields: Vec<&str> = part.split(',').collect();
            if fields.len() != 5 {
                continue;
            }
            let (Ok(x), Ok(y), Ok(w), Ok(h), Ok(p)) = (
                fields[0].parse::<i32>(),
                fields[1].parse::<i32>(),
                fields[2].parse::<u32>(),
                fields[3].parse::<u32>(),
                fields[4].parse::<u8>(),
            ) else {
                continue;
            };
            if w > 0 && h > 0 {
                out.push(MonitorInfo {
                    id: (idx + 1) as u32,
                    name: format!("Display {}", idx + 1),
                    x,
                    y,
                    width: w,
                    height: h,
                    is_primary: p != 0,
                });
            }
        }
    }
    if out.is_empty() {
        out.push(MonitorInfo {
            id: 1,
            name: "Display 1".to_string(),
            x: 0,
            y: 0,
            width: fallback_w.max(1),
            height: fallback_h.max(1),
            is_primary: true,
        });
    }
    out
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
        monitors: &[MonitorInfo],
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
        if !monitors.is_empty() {
            properties.insert("m".to_string(), encode_monitors_txt(monitors));
        }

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
                        let monitors = decode_monitors_txt(
                            info.get_property_val_str("m"),
                            screen_width,
                            screen_height,
                        );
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
                            monitors,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitors_txt_roundtrips_dual_windows_displays() {
        let monitors = vec![
            MonitorInfo {
                id: 1,
                name: "Display 1".into(),
                x: 0,
                y: 0,
                width: 2560,
                height: 1440,
                is_primary: true,
            },
            MonitorInfo {
                id: 2,
                name: "Display 2".into(),
                x: 2560,
                y: 180,
                width: 1920,
                height: 1080,
                is_primary: false,
            },
        ];
        let encoded = encode_monitors_txt(&monitors);
        let decoded = decode_monitors_txt(Some(&encoded), 4480, 1440);
        assert_eq!(decoded, monitors);
    }
}
