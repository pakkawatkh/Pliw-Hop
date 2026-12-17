use pliw_hop_protocol::Frame;
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;

pub const CHUNK_SIZE: usize = 64 * 1024; // 64 KiB

#[derive(Debug, Error)]
pub enum TransferError {
    #[error("checksum mismatch: expected {expected}, got {actual}")]
    ChecksumMismatch { expected: String, actual: String },
    #[error("unexpected offset {got}, expected {expected}")]
    UnexpectedOffset { expected: u64, got: u64 },
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

pub struct FileTransferSender;

impl FileTransferSender {
    pub fn build_frames(file_name: String, data: &[u8]) -> (String, Frame, Vec<Frame>) {
        let transfer_id = Uuid::new_v4().to_string();
        let checksum = sha256_hex(data);
        let offer = Frame::FileOffer {
            transfer_id: transfer_id.clone(),
            file_name,
            total_size: data.len() as u64,
            sha256: checksum,
        };
        let chunks = data
            .chunks(CHUNK_SIZE)
            .enumerate()
            .map(|(idx, slice)| Frame::FileChunk {
                transfer_id: transfer_id.clone(),
                offset: (idx * CHUNK_SIZE) as u64,
                data: slice.to_vec(),
            })
            .collect();
        (transfer_id, offer, chunks)
    }
}

pub struct FileTransferReceiver {
    pub transfer_id: String,
    pub file_name: String,
    pub expected_size: u64,
    pub expected_sha256: String,
    buffer: Vec<u8>,
}

impl FileTransferReceiver {
    pub fn new(
        transfer_id: String,
        file_name: String,
        expected_size: u64,
        expected_sha256: String,
    ) -> Self {
        Self {
            transfer_id,
            file_name,
            expected_size,
            expected_sha256,
            buffer: Vec::with_capacity(expected_size as usize),
        }
    }

    pub fn push_chunk(&mut self, offset: u64, data: &[u8]) -> Result<bool, TransferError> {
        let current = self.buffer.len() as u64;
        if offset != current {
            return Err(TransferError::UnexpectedOffset {
                expected: current,
                got: offset,
            });
        }
        self.buffer.extend_from_slice(data);
        Ok(self.buffer.len() as u64 >= self.expected_size)
    }

    pub fn finalize(self) -> Result<Vec<u8>, TransferError> {
        let actual = sha256_hex(&self.buffer);
        if actual != self.expected_sha256 {
            return Err(TransferError::ChecksumMismatch {
                expected: self.expected_sha256,
                actual,
            });
        }
        Ok(self.buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunked_file_transfer_verifies_sha256() {
        let payload: Vec<u8> = (0..(CHUNK_SIZE * 2 + 123)).map(|i| (i % 251) as u8).collect();
        let (id, offer, chunks) = FileTransferSender::build_frames("demo.bin".into(), &payload);
        assert_eq!(chunks.len(), 3);

        let (file_name, total_size, sha) = match offer {
            Frame::FileOffer {
                file_name,
                total_size,
                sha256,
                ..
            } => (file_name, total_size, sha256),
            _ => panic!("expected FileOffer"),
        };

        let mut rx = FileTransferReceiver::new(id, file_name, total_size, sha);
        let mut done = false;
        for chunk in chunks {
            if let Frame::FileChunk { offset, data, .. } = chunk {
                done = rx.push_chunk(offset, &data).expect("push");
            }
        }
        assert!(done);
        let assembled = rx.finalize().expect("checksum valid");
        assert_eq!(assembled, payload);
    }
}
