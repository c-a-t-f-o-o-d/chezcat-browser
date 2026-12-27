use super::*;
use super::handshake::{Handshake, Request};

const ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";
const RESPONSE: &str = "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\
    Connection: Upgrade\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\
    Sec-WebSocket-Protocol: chat\r\n\r\n";

fn limits() -> Limits {
    Limits {
        handshake: 8192, headers: 32, protocols: 8, frame: 65536, message: 131072,
        fragments: 64, output: 262144, frames: 512, controls: 32, wire_bytes: 524288,
    }
}

fn nonce(bytes: &mut [u8]) -> bool {
    bytes.copy_from_slice(b"the sample nonce");
    true
}

fn mask(bytes: &mut [u8]) -> bool {
    bytes.copy_from_slice(&[0x37, 0xfa, 0x21, 0x3d]);
    true
}

fn request() -> Request<'static> {
    Request {
        authority: "server.example.com", target: "/chat", origin: "http://example.com",
        protocols: &["chat", "superchat"],
    }
}

fn start() -> Handshake<'static> {
    Handshake::start(request(), limits(), nonce, || false).unwrap().0
}

fn open() -> Client {
    start().receive(&mut RESPONSE.as_bytes(), || false).unwrap().unwrap()
}

fn read(c: &mut Client, mut input: &[u8]) -> Result<Event> {
    c.receive(&mut input, mask, || false)
}

fn message(kind: Kind, bytes: &[u8]) -> Result<Event> {
    Ok(Event::Message { kind, bytes: bytes.to_vec() })
}

fn unmask(data: &[u8]) -> Vec<u8> {
    assert_ne!(data[1] & 128, 0);
    let start = match data[1] & 127 { 126 => 4, 127 => 10, _ => 2 };
    let key = &data[start..start + 4];
    data[start + 4..].iter().enumerate().map(|(i, b)| b ^ key[i % 4]).collect()
}

#[test]
fn opening_exchange_from_rfc_6455() {
    let (mut h, bytes) = Handshake::start(request(), limits(), nonce, || false).unwrap();
    assert_eq!(bytes, b"GET /chat HTTP/1.1\r\nHost: server.example.com\r\nUpgrade: websocket\r\n\
        Connection: Upgrade\r\nOrigin: http://example.com\r\nSec-WebSocket-Protocol: chat, superchat\r\n\
        Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n");
    for b in &RESPONSE.as_bytes()[..RESPONSE.len() - 1] {
        assert!(h.receive(&mut std::slice::from_ref(b), || false).unwrap().is_none());
    }
    let mut rest = &[10, 129, 2, 72, 105][..];
    let mut c = h.receive(&mut rest, || false).unwrap().unwrap();
    assert_eq!(c.protocol(), Some("chat"));
    assert_eq!(c.receive(&mut rest, mask, || false), message(Kind::Text, b"Hi"));
    assert!(rest.is_empty());
    assert_eq!(h.receive(&mut rest, || false).err(), Some(Error::Closed));
}

#[test]
fn origin_target_and_protocol_validation() {
    for r in [
        Request { origin: "https://example.org/path", ..request() },
        Request { authority: "a.test\r\nX: y", ..request() },
        Request { authority: "user@a.test", ..request() },
        Request { authority: "[::1]:65536", ..request() },
        Request { target: "https://example.org/chat", ..request() },
        Request { target: "/bad%1", ..request() },
        Request { target: "/path#fragment", ..request() },
        Request { target: "/bad target", ..request() },
    ] {
        assert_eq!(Handshake::start(r, limits(), nonce, || false).err(), Some(Error::Request));
    }
    for protocols in [&["chat", "chat"][..], &["a,b"], &[""], &["bad\tname"]] {
        let r = Request { protocols, ..request() };
        assert_eq!(Handshake::start(r, limits(), nonce, || false).err(), Some(Error::Subprotocol));
    }
    let r = Request { protocols: &[], origin: "null", authority: "[::1]:80", target: "/%20?a=1&b=2" };
    let (mut h, bytes) = Handshake::start(r, limits(), nonce, || false).unwrap();
    assert!(!String::from_utf8(bytes).unwrap().contains("Sec-WebSocket-Protocol"));
    let response = RESPONSE.replace("Sec-WebSocket-Protocol: chat\r\n", "")
        .replace("Connection: Upgrade", "coNNection: keep-alive, UpGRaDe")
        .replace("Upgrade: websocket", "UPGRADE:\tWEBSOCKET ").replace(ACCEPT, &format!("\t{ACCEPT} "));
    assert_eq!(h.receive(&mut response.as_bytes(), || false).unwrap().unwrap().protocol(), None);
}

#[test]
fn reject_bad_upgrade_and_extensions() {
    for (from, to, error) in [
        ("101", "302", Error::Status(302)),
        ("HTTP/1.1", "HTTP/1.0", Error::Handshake),
        (ACCEPT, "wrong", Error::Handshake),
        ("Upgrade: websocket", "Upgrade: h2c", Error::Handshake),
        ("Connection: Upgrade", "Connection: NotUpgrade", Error::Handshake),
        ("Connection: Upgrade", "Connection: close, Upgrade", Error::Handshake),
        ("Connection:", "Connection :", Error::Handshake),
        ("Connection:", " Connection:", Error::Handshake),
        ("Sec-WebSocket-Accept:", "Sec-WebSocket-Accept: x\r\nSec-WebSocket-Accept:", Error::Handshake),
        ("chat", "Chat", Error::Subprotocol),
        ("chat", "chat, superchat", Error::Subprotocol),
        ("chat", "chat\r\nSec-WebSocket-Protocol: chat", Error::Subprotocol),
        ("Sec-WebSocket-Protocol: chat\r\n", "", Error::Subprotocol),
        ("chat", "chat\r\nSec-WebSocket-Extensions: permessage-deflate", Error::Extension),
        ("chat", "chat\r\nContent-Length: 0", Error::Handshake),
        ("\r\n", "\n", Error::Handshake),
    ] {
        let mut h = start();
        let response = RESPONSE.replace(from, to);
        assert_eq!(h.receive(&mut response.as_bytes(), || false).err(), Some(error), "{to}");
        assert_eq!(h.receive(&mut RESPONSE.as_bytes(), || false).err(), Some(Error::Closed));
    }
    assert_eq!(start().receive(&mut &[255][..], || false).err(), Some(Error::Handshake));
}

#[test]
fn handshake_limits_cancellation_and_eof() {
    for l in [Limits { protocols: 1, ..limits() }, Limits { output: 64, ..limits() },
        Limits { handshake: 50, ..limits() }] {
        assert_eq!(Handshake::start(request(), l, nonce, || false).err(), Some(Error::Limit));
    }
    assert_eq!(Handshake::start(request(), limits(), |_| false, || false).err(), Some(Error::Random));
    assert_eq!(Handshake::start(request(), limits(), nonce, || true).err(), Some(Error::Cancelled));
    let mut h = start();
    assert_eq!(h.receive(&mut RESPONSE.as_bytes(), || true).err(), Some(Error::Cancelled));
    assert_eq!(h.finish(), Err(Error::Closed));
    let mut h = start();
    assert!(h.receive(&mut &b"HTTP/"[..], || false).unwrap().is_none());
    assert_eq!(h.finish(), Err(Error::Truncated));
    for (l, input) in [
        (Limits { headers: 3, ..limits() }, RESPONSE.to_owned()),
        (Limits { handshake: 512, ..limits() }, "x".repeat(513)),
    ] {
        let (mut h, _) = Handshake::start(request(), l, nonce, || false).unwrap();
        assert_eq!(h.receive(&mut input.as_bytes(), || false).err(), Some(Error::Limit));
    }
}

#[test]
fn hello_and_ping_from_rfc_6455() {
    let mut c = open();
    assert_eq!(read(&mut c, b"\x81\x05Hello"), message(Kind::Text, b"Hello"));
    c.send(Kind::Text, true, b"Hello", mask, || false).unwrap();
    let wire = [0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58];
    assert_eq!(c.buffered(), 5);
    assert_eq!(c.take_output(), wire);
    assert_eq!(c.buffered(), 0);
    assert_eq!(read(&mut c, b"\x01\x03Hel"), Ok(Event::Fragment));
    assert_eq!(read(&mut c, b"\x89\x05Hello"), Ok(Event::Ping(b"Hello".to_vec())));
    let mut pong = wire;
    pong[0] = 0x8a;
    assert_eq!(c.take_output(), pong);
    assert_eq!(read(&mut c, b"\x8a\x01x"), Ok(Event::Pong(vec![120])));
    assert!(c.take_output().is_empty());
    assert_eq!(read(&mut c, b"\x80\x02lo"), message(Kind::Text, b"Hello"));
}

#[test]
fn binary_length_boundaries_and_split_input() {
    for n in [0usize, 1, 125, 126, 256, 65535, 65536] {
        let mut c = open();
        let data = vec![255; n];
        let mut head = vec![130];
        match n {
            0..=125 => head.push(n as u8),
            126..=65535 => {
                head.push(126);
                head.extend_from_slice(&(n as u16).to_be_bytes());
            }
            _ => {
                head.push(127);
                head.extend_from_slice(&(n as u64).to_be_bytes());
            }
        }
        let wire = [&head[..], &data].concat();
        for chunk in wire[..wire.len() - 1].chunks(3) {
            assert_eq!(read(&mut c, chunk), Ok(Event::NeedInput));
        }
        assert_eq!(read(&mut c, &wire[wire.len() - 1..]), message(Kind::Binary, &data));
        c.send(Kind::Binary, true, &data, mask, || false).unwrap();
        let masked = c.take_output();
        head[1] |= 128;
        assert_eq!(masked[..head.len()], head);
        assert_eq!(unmask(&masked), data);
    }
}

fn fails(c: &mut Client, bad: &[u8], expected: Error, code: u16) {
    assert_eq!(read(c, bad), Err(expected));
    let output = c.take_output();
    assert_eq!(output[0], 136);
    assert_eq!(unmask(&output), code.to_be_bytes());
    assert_eq!(read(c, &[130, 0]), Err(Error::Closed));
    assert!(c.take_output().is_empty());
    assert_eq!(c.finish(true), Ok(Closed { code: 1006, clean: false }));
}

#[test]
fn malformed_frames_are_terminal() {
    for input in [
        &[0x80, 0][..], &[0x81, 128], &[0x82, 126, 0, 125],
        &[0x82, 127, 0, 0, 0, 0, 0, 0, 255, 255],
        &[0x82, 127, 128, 0, 0, 0, 0, 0, 0, 0],
        &[0x89, 126], &[0x88, 1, 3], &[0x09], &[0x08], &[0x0a],
        &[0xc1], &[0xa2], &[0x91],
    ] {
        fails(&mut open(), input, Error::Protocol, 1002);
    }
    for op in [3, 4, 5, 6, 7, 11, 12, 13, 14, 15] {
        fails(&mut open(), &[128 | op], Error::Protocol, 1002);
    }
    let mut c = open();
    assert_eq!(read(&mut c, &[2, 0]), Ok(Event::Fragment));
    fails(&mut c, &[129, 0], Error::Protocol, 1002);
}

#[test]
fn fragmented_text_and_binary() {
    let data = "a€🙂".as_bytes();
    for cut in 0..=data.len() {
        let mut c = open();
        let (left, right) = data.split_at(cut);
        assert_eq!(read(&mut c, &[&[1, left.len() as u8][..], left].concat()), Ok(Event::Fragment));
        assert_eq!(read(&mut c, &[137, 0]), Ok(Event::Ping(vec![])));
        c.take_output();
        assert_eq!(read(&mut c, &[&[128, right.len() as u8][..], right].concat()),
            message(Kind::Text, data));
        c.send(Kind::Text, false, left, mask, || false).unwrap();
        assert_eq!(unmask(&c.take_output()), left);
        c.send(Kind::Ping, true, &[], mask, || false).unwrap();
        assert_eq!(c.take_output()[0], 137);
        c.send(Kind::Continuation, true, right, mask, || false).unwrap();
        assert_eq!(unmask(&c.take_output()), right);
    }
    let mut c = open();
    assert_eq!(read(&mut c, &[2, 1, 255]), Ok(Event::Fragment));
    assert_eq!(read(&mut c, &[0, 1, 254]), Ok(Event::Fragment));
    assert_eq!(read(&mut c, &[128, 0]), message(Kind::Binary, &[255, 254]));
    let mut long = vec![65; 4095];
    long.extend_from_slice("🙂".as_bytes());
    c.send(Kind::Text, true, &long, mask, || false).unwrap();
    assert_eq!(unmask(&c.take_output()), long);
}

#[test]
fn invalid_utf8_in_text_and_close() {
    for bad in [&[129, 1, 255][..], &[129, 2, 192, 128], &[129, 3, 237, 160, 128],
        &[129, 1, 224], &[129, 4, 244, 144, 128, 128], &[136, 3, 3, 232, 255]] {
        fails(&mut open(), bad, Error::Utf8, 1007);
    }
    let mut c = open();
    read(&mut c, &[1, 1, 240]).unwrap();
    read(&mut c, &[0, 1, 159]).unwrap();
    fails(&mut c, &[128, 1, 65], Error::Utf8, 1007);
    let mut c = open();
    c.send(Kind::Text, false, &[226], mask, || false).unwrap();
    c.take_output();
    assert_eq!(c.send(Kind::Continuation, true, b"a", mask, || false), Err(Error::Utf8));
    assert!(c.take_output().is_empty());
    c.send(Kind::Continuation, true, &[130, 172], mask, || false).unwrap();
}

#[test]
fn masks_are_requested_per_frame_and_writes_are_atomic() {
    let mut c = open();
    let mut sequence = 0;
    let mut fresh = |bytes: &mut [u8]| {
        sequence += 1;
        bytes.fill(sequence);
        true
    };
    c.send(Kind::Binary, true, b"abcd", &mut fresh, || false).unwrap();
    assert_eq!(c.buffered(), 4);
    assert_eq!(c.send(Kind::Text, false, b"text", |_| false, || false), Err(Error::Random));
    let mut steps = 0;
    assert_eq!(c.send(Kind::Binary, true, &[1; 8192], &mut fresh, || {
        steps += 1;
        steps == 4
    }), Err(Error::Cancelled));
    assert_eq!(c.buffered(), 4);
    assert_eq!(c.take_output(), [130, 132, 1, 1, 1, 1, 96, 99, 98, 101]);
    c.receive(&mut &[137, 1, 42][..], &mut fresh, || false).unwrap();
    assert_eq!(c.take_output(), [138, 129, 3, 3, 3, 3, 41]);
    c.close(None, "", &mut fresh, || false).unwrap();
    assert_eq!(c.take_output(), [136, 128, 4, 4, 4, 4]);
    let mut c = open();
    assert_eq!(c.receive(&mut &[137, 0][..], |_| false, || false), Err(Error::Random));
    assert!(c.take_output().is_empty());
    assert_eq!(read(&mut c, &[129, 0]), Err(Error::Closed));
}

#[test]
fn peer_close_and_transport_completion() {
    let mut c = open();
    read(&mut c, &[1, 1, 226]).unwrap();
    let payload = [3, 232, b'o', b'k'];
    assert_eq!(read(&mut c, &[136, 4, 3, 232, 111, 107]),
        Ok(Event::Closing { code: Some(1000), reason: "ok".into() }));
    assert_eq!(read(&mut c, &[136, 0]), Err(Error::Closed));
    assert_eq!(c.close(None, "", mask, || false), Err(Error::Closed));
    assert_eq!(unmask(&c.take_output()), payload);
    assert_eq!(c.finish(true), Ok(Closed { code: 1000, clean: true }));
    assert_eq!(c.finish(true), Err(Error::Closed));
    let mut c = open();
    read(&mut c, &[136, 0]).unwrap();
    assert!(unmask(&c.take_output()).is_empty());
    assert_eq!(c.finish(true), Ok(Closed { code: 1005, clean: true }));
    let mut c = open();
    read(&mut c, &[136, 0]).unwrap();
    assert_eq!(c.finish(false), Ok(Closed { code: 1005, clean: false }));
    let mut c = open();
    assert_eq!(read(&mut c, &[130, 3, 42]), Ok(Event::NeedInput));
    assert_eq!(c.finish(false), Ok(Closed { code: 1006, clean: false }));
}

#[test]
fn local_close_and_crossing_frames() {
    let mut c = open();
    c.close(Some(4000), "bye", mask, || false).unwrap();
    assert_eq!(unmask(&c.take_output()), b"\x0f\xa0bye");
    assert_eq!(c.send(Kind::Text, true, b"x", mask, || false), Err(Error::Closed));
    assert_eq!(read(&mut c, &[129, 1, 65]), Ok(Event::Discarded));
    assert_eq!(read(&mut c, &[137, 0]), Ok(Event::Ping(vec![])));
    assert_eq!(c.take_output()[0], 138);
    assert_eq!(read(&mut c, &[136, 2, 3, 233]),
        Ok(Event::Closing { code: Some(1001), reason: String::new() }));
    assert!(c.take_output().is_empty());
    assert_eq!(c.finish(true), Ok(Closed { code: 1001, clean: true }));
}

#[test]
fn close_code_and_reason_bounds() {
    for code in [0u16, 999, 1004, 1005, 1006, 1010, 1015, 1016, 2999, 5000, 65535] {
        let [a, b] = code.to_be_bytes();
        let mut c = open();
        assert_eq!(c.close(Some(code), "", mask, || false), Err(Error::Protocol));
        fails(&mut c, &[136, 2, a, b], Error::Protocol, 1002);
    }
    for code in 1011u16..=1014 {
        let [a, b] = code.to_be_bytes();
        let mut c = open();
        read(&mut c, &[136, 2, a, b]).unwrap();
        assert!(unmask(&c.take_output()).is_empty());
        assert_eq!(c.finish(true).unwrap().code, code);
    }
    let mut c = open();
    assert_eq!(c.close(None, "x", mask, || false), Err(Error::Protocol));
    assert_eq!(c.close(Some(1000), &"€".repeat(42), mask, || false), Err(Error::Limit));
    c.close(Some(1000), &"€".repeat(41), mask, || false).unwrap();
    assert_eq!(unmask(&c.take_output()).len(), 125);
}

#[test]
fn limits_and_receive_cancellation() {
    for (l, bytes) in [
        (Limits { frames: 0, ..limits() }, &[130, 0][..]),
        (Limits { controls: 0, ..limits() }, &[137, 0]),
        (Limits { wire_bytes: 3, ..limits() }, &[130, 2]),
        (Limits { frame: 2, ..limits() }, &[130, 3]),
        (Limits { message: 2, ..limits() }, &[129, 3]),
        (limits(), &[130, 127, 127, 255, 255, 255, 255, 255, 255, 255]),
    ] {
        fails(&mut Client::new(l, None), bytes, Error::Limit, 1009);
    }
    for l in [Limits { fragments: 1, ..limits() }, Limits { message: 1, ..limits() }] {
        let mut c = Client::new(l, None);
        read(&mut c, &[1, 1, 65]).unwrap();
        fails(&mut c, &[128, 1, 66], Error::Limit, 1009);
    }
    let mut c = open();
    let mut polls = 0;
    let mut bytes = vec![130, 126, 32, 0];
    bytes.extend_from_slice(&[1; 8192]);
    assert_eq!(c.receive(&mut bytes.as_slice(), mask, || {
        polls += 1;
        polls == 3
    }), Err(Error::Cancelled));
    assert!(c.take_output().is_empty());
    assert_eq!(read(&mut c, &[129, 0]), Err(Error::Closed));
}

#[test]
fn outbound_limits_and_sequence_errors() {
    let mut c = Client::new(Limits { output: 7, ..limits() }, None);
    for (kind, fin) in [(Kind::Continuation, true), (Kind::Close, true), (Kind::Ping, false)] {
        assert_eq!(c.send(kind, fin, &[], mask, || false), Err(Error::Protocol));
    }
    assert_eq!(c.send(Kind::Ping, true, &[0; 126], mask, || false), Err(Error::Protocol));
    c.send(Kind::Binary, false, &[1], mask, || false).unwrap();
    assert_eq!(c.send(Kind::Text, true, &[], mask, || false), Err(Error::Protocol));
    assert_eq!(c.send(Kind::Continuation, true, &[], mask, || false), Err(Error::Output));
    assert_eq!(c.take_output().len(), 7);
    c.send(Kind::Continuation, true, &[], mask, || false).unwrap();
    assert_eq!(read(&mut c, &[137, 0]), Err(Error::Output));
    assert_eq!(read(&mut c, &[137, 0]), Err(Error::Closed));
}

#[test]
fn shutdown_preserves_required_replies() {
    for initiated in [true, false] {
        let mut c = open();
        c.send(Kind::Binary, true, b"unused", mask, || false).unwrap();
        read(&mut c, &[137, 1, 41]).unwrap();
        read(&mut c, &[137, 1, 42]).unwrap();
        if initiated { c.close(None, "", mask, || false).unwrap(); }
        read(&mut c, &[136, 0]).unwrap();
        assert_eq!(c.buffered(), 0);
        assert_eq!(c.take_output(), [
            138, 129, 55, 250, 33, 61, 29, 136, 128, 55, 250, 33, 61,
        ]);
        assert!(c.finish(true).unwrap().clean);
    }
}
