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
    pub trusted_peers: HashSet<String>,
}

impl PairingState {
    pub fn new() -> Self {
        Self {
            active_pin: generate_pin(),
            trusted_peers: HashSet::new(),
        }
    }

    pub fn rotate_pin(&mut self) -> &str {
        self.active_pin = generate_pin();
        &self.active_pin
    }

    pub fn authorize(&mut self, remote_device_id: &str, supplied_hash: &str) -> bool {
        if verify_pin(remote_device_id, &self.active_pin, supplied_hash) {
            self.trusted_peers.insert(remote_device_id.to_string());
            true
        } else {
            false
        }
    }

    pub fn is_trusted(&self, remote_device_id: &str) -> bool {
        self.trusted_peers.contains(remote_device_id)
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
    fn pin_generation_and_authorization() {
        let mut state = PairingState::new();
        assert_eq!(state.active_pin.len(), 6);
        assert!(state.active_pin.chars().all(|c| c.is_ascii_digit()));

        let hash = hash_pin("win-pc-1", &state.active_pin);
        assert!(state.authorize("win-pc-1", &hash));
        assert!(state.is_trusted("win-pc-1"));
        assert!(!state.authorize("win-pc-2", "wrong-hash"));
    }
}
