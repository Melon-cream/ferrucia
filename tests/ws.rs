use std::net::SocketAddr;
use std::time::Duration;

use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn handshake_request() -> String {
    // Sec-WebSocket-Key is a 16-byte value, base64 encoded; the server does not validate which one.
    "GET /ws HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n".to_owned()
}

/// Writes a masked client text frame (clients must mask frames per RFC 6455).
async fn write_text(stream: &mut TcpStream, text: &str) -> std::io::Result<()> {
    let payload = text.as_bytes();
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x81);
    if payload.len() < 126 {
        frame.push(0x80 | payload.len() as u8);
    } else {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    }
    let mask = [0x37u8, 0xfa, 0x21, 0x3d];
    frame.extend_from_slice(&mask);
    for (index, byte) in payload.iter().enumerate() {
        frame.push(byte ^ mask[index % 4]);
    }
    stream.write_all(&frame).await?;
    stream.flush().await
}

#[derive(Debug)]
struct Frame {
    opcode: u8,
    payload: Vec<u8>,
}

async fn read_frame(stream: &mut TcpStream) -> std::io::Result<Frame> {
    let mut header = [0u8; 2];
    stream.read_exact(&mut header).await?;
    let opcode = header[0] & 0x0f;
    let masked = header[1] & 0x80 != 0;
    let mut length = u64::from(header[1] & 0x7f);
    if length == 126 {
        let mut ext = [0u8; 2];
        stream.read_exact(&mut ext).await?;
        length = u64::from(u16::from_be_bytes(ext));
    } else if length == 127 {
        let mut ext = [0u8; 8];
        stream.read_exact(&mut ext).await?;
        length = u64::from_be_bytes(ext);
    }
    let mut mask = [0u8; 4];
    if masked {
        stream.read_exact(&mut mask).await?;
    }
    let mut payload = vec![0u8; length as usize];
    stream.read_exact(&mut payload).await?;
    if masked {
        for (index, byte) in payload.iter_mut().enumerate() {
            *byte ^= mask[index % 4];
        }
    }
    Ok(Frame { opcode, payload })
}

async fn connect(addr: SocketAddr) -> std::io::Result<TcpStream> {
    let mut stream = TcpStream::connect(addr).await?;
    stream.write_all(handshake_request().as_bytes()).await?;
    stream.flush().await?;

    let mut response = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        stream.read_exact(&mut byte).await?;
        response.push(byte[0]);
        if response.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let head = String::from_utf8_lossy(&response);
    assert!(head.contains("101"), "unexpected upgrade response: {head}");
    Ok(stream)
}

async fn serve(app: Application) -> (SocketAddr, tokio::task::JoinHandle<()>) {
    app.boot().await.expect("boot");
    let router = app.into_router();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let server = tokio::spawn(async move {
        let _ = laravel::axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await;
    });
    (addr, server)
}

/// Reads frames until a close frame or EOF, returning the text payloads received.
async fn read_until_close(stream: &mut TcpStream) -> Vec<String> {
    let mut texts = Vec::new();
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(5), read_frame(stream))
            .await
            .expect("frame before timeout");
        let Ok(frame) = frame else {
            break;
        };
        if frame.opcode == 8 {
            break;
        }
        if frame.opcode == 1 {
            texts.push(String::from_utf8_lossy(&frame.payload).into_owned());
        }
        if stream.peer_addr().is_err() {
            break;
        }
    }
    texts
}

#[laravel::test]
async fn ws_rejects_unauthenticated_first_message_immediately(app: Application) {
    let (addr, server) = serve(app).await;
    let mut stream = connect(addr).await.expect("connect");

    write_text(&mut stream, r#"{"type":"mark_read","channel_id":1}"#)
        .await
        .expect("sent");
    let texts = read_until_close(&mut stream).await;

    assert!(
        texts.iter().any(|text| text.contains("The first message must be an auth message.")),
        "expected the auth warning, got: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| text.contains("UNAUTHORIZED")),
        "expected the unauthorized error, got: {texts:?}"
    );
    server.abort();
}

#[laravel::test]
async fn ws_rejects_a_bad_token_and_closes(app: Application) {
    let (addr, server) = serve(app).await;
    let mut stream = connect(addr).await.expect("connect");

    write_text(&mut stream, r#"{"type":"auth","token":"wrong-token"}"#)
        .await
        .expect("sent");
    let texts = read_until_close(&mut stream).await;

    assert!(
        texts.iter().any(|text| text.contains("UNAUTHORIZED")),
        "expected the unauthorized error, got: {texts:?}"
    );
    assert!(!texts.iter().any(|text| text.contains("auth_ok")));
    server.abort();
}

#[laravel::test]
async fn ws_closes_a_connection_that_sends_more_than_100_messages_per_minute(app: Application) {
    let (addr, server) = serve(app).await;
    let mut stream = connect(addr).await.expect("connect");

    write_text(&mut stream, r#"{"type":"auth","token":"test-token"}"#)
        .await
        .expect("sent");
    let first = tokio::time::timeout(Duration::from_secs(5), read_frame(&mut stream))
        .await
        .expect("auth reply")
        .expect("frame");
    assert_eq!(first.opcode, 1);
    assert!(String::from_utf8_lossy(&first.payload).contains("auth_ok"));

    for _ in 0..101 {
        write_text(&mut stream, "not-json").await.expect("sent");
    }

    let texts = read_until_close(&mut stream).await;
    assert!(
        texts.iter().any(|text| text.contains("RATE_LIMITED")),
        "expected the rate limit error, got: {texts:?}"
    );
    server.abort();
}
