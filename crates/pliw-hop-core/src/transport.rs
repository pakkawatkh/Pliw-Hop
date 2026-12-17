use pliw_hop_protocol::{decode_frame, encode_frame, Frame, ProtocolError, MAX_FRAME_BYTES};
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const DEFAULT_PORT: u16 = 24816;

#[derive(Debug, Error)]
pub enum TransportError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("protocol error: {0}")]
    Protocol(#[from] ProtocolError),
}

pub async fn write_frame<W: AsyncWrite + Unpin>(
    writer: &mut W,
    frame: &Frame,
) -> Result<(), TransportError> {
    let bytes = encode_frame(frame)?;
    writer.write_all(&bytes).await?;
    writer.flush().await?;
    Ok(())
}

pub async fn read_frame<R: AsyncRead + Unpin>(reader: &mut R) -> Result<Frame, TransportError> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len > MAX_FRAME_BYTES {
        return Err(TransportError::Protocol(ProtocolError::FrameTooLarge(len)));
    }
    let mut full = vec![0u8; 4 + len];
    full[..4].copy_from_slice(&len_buf);
    reader.read_exact(&mut full[4..]).await?;
    let (frame, _) = decode_frame(&full)?;
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::{TcpListener, TcpStream};

    #[tokio::test]
    async fn loopback_tcp_frame_exchange() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");

        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let frame = read_frame(&mut stream).await.expect("read");
            write_frame(&mut stream, &frame).await.expect("echo");
        });

        let mut client = TcpStream::connect(addr).await.expect("connect");
        let ping = Frame::Heartbeat { timestamp_ms: 999 };
        write_frame(&mut client, &ping).await.expect("write");
        let echoed = read_frame(&mut client).await.expect("read echo");
        assert_eq!(echoed, ping);

        server.await.expect("server join");
    }
}
