pub mod discovery;
pub mod keymap;
pub mod pairing;
pub mod topology;
pub mod transfer;
pub mod transport;

pub use discovery::{
    decode_monitors_txt, encode_monitors_txt, DiscoveredPeer, DiscoveryService, SERVICE_TYPE,
};
pub use keymap::translate_keycode;
pub use pairing::{generate_pin, hash_pin, verify_pin, PairingState};
pub use topology::{
    apply_layout_sync_delta, check_return_to_peer, clamp_point_in_monitors,
    compute_layout_sync_delta, normalize_monitors, snap_to_anchor, snap_to_anchor_multi,
    union_bounds, ControlOwner, EdgeAction, EdgeStateMachine, ScreenBounds, ScreenNode,
};
pub use transfer::{sha256_hex, FileTransferReceiver, FileTransferSender, CHUNK_SIZE};
pub use transport::{read_frame, write_frame, TransportError, DEFAULT_PORT};
