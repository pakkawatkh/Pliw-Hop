use rand::Rng;
use sha2::{Digest, Sha256};
use std::collections::HashSet;

pub fn generate_pin() -> String {
    let mut rng = rand::thread_rng();
    let code: u32 = rng.gen_range(0..1_000_000);
    format!("{:06}", code)
}

pub fn hash_pin(device_id: &str, pin: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(device_id.as_bytes());
    hasher.update(b":");
    hasher.update(pin.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn verify_pin(device_id: &str, expected_pin: &str, supplied_hash: &str) -> bool {
    hash_pin(device_id, expected_pin) == supplied_hash
}

#[derive(Debug, Clone)]
pub struct PairingState {
    pub active_pin: String,
    pub require_pin: bool,
    pub last_connected_pin: Option<String>,
    pub trusted_peers: HashSet<String>,
}

impl PairingState {
    pub fn new() -> Self {
        Self {
            active_pin: generate_pin(),
            require_pin: true,
            last_connected_pin: None,
            trusted_peers: HashSet::new(),
        }
    }

    pub fn rotate_pin(&mut self) -> &str {
        self.active_pin = generate_pin();
        &self.active_pin
    }

    pub fn set_custom_pin(&mut self, pin: String) -> Result<&str, &'static str> {
        let trimmed = pin.trim();
        if trimmed.is_empty() || trimmed.len() > 16 {
            return Err("PIN must be 1–16 characters");
        }
        self.active_pin = trimmed.to_string();
        Ok(&self.active_pin)
    }

    pub fn set_require_pin(&mut self, require: bool) {
        self.require_pin = require;
    }

    pub fn authorize(&mut self, remote_device_id: &str, supplied_hash: &str) -> bool {
        if !self.require_pin {
            self.trusted_peers.insert(remote_device_id.to_string());
            return true;
        }
        if verify_pin(remote_device_id, &self.active_pin, supplied_hash) {
            self.trusted_peers.insert(remote_device_id.to_string());
            self.last_connected_pin = Some(self.active_pin.clone());
            true
        } else {
            false
        }
    }

    pub fn record_outbound_pin(&mut self, pin: &str) {
        let trimmed = pin.trim();
        if !trimmed.is_empty() {
            self.last_connected_pin = Some(trimmed.to_string());
        }
    }

    pub fn is_trusted(&self, remote_device_id: &str) -> bool {
        self.trusted_peers.contains(remote_device_id)
    }

    pub fn trust_peer(&mut self, remote_device_id: &str) {
        self.trusted_peers.insert(remote_device_id.to_string());
    }

    pub fn untrust_peer(&mut self, remote_device_id: &str) {
        self.trusted_peers.remove(remote_device_id);
    }
}

impl Default for PairingState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_generation_custom_and_no_pin_mode() {
        let mut state = PairingState::new();
        assert_eq!(state.active_pin.len(), 6);

        state.set_custom_pin("1234".into()).expect("custom pin");
        let hash = hash_pin("win-pc-1", "1234");
        assert!(state.authorize("win-pc-1", &hash));
        assert_eq!(state.last_connected_pin.as_deref(), Some("1234"));
        assert!(!state.authorize("win-pc-2", "wrong-hash"));

        // No-PIN mode accepts any peer without matching hash
        state.set_require_pin(false);
        assert!(state.authorize("win-pc-3", ""));
        assert!(state.is_trusted("win-pc-3"));
    }
}
