pub mod discovery;
pub mod keymap;
pub mod pairing;
pub mod topology;
pub mod transfer;
pub mod transport;

pub use discovery::{DiscoveredPeer, DiscoveryService, SERVICE_TYPE};
pub use keymap::translate_keycode;
pub use pairing::{generate_pin, hash_pin, verify_pin, PairingState};
pub use topology::{
    snap_to_anchor, ControlOwner, EdgeAction, EdgeStateMachine, ScreenBounds, ScreenNode,
};
pub use transfer::{FileTransferReceiver, FileTransferSender, CHUNK_SIZE};
pub use transport::{read_frame, write_frame, TransportError, DEFAULT_PORT};
