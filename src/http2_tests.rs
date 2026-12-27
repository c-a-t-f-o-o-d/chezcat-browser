use super::*;
use hpack::{Account, Bound, Form};

fn limits() -> Limits {
    let n = Bound { value: u32::MAX as u64, octets: 8 };
    Limits {
        compression: hpack::Limits {
            field_index: n, name_index: n, table_update: n,
            encoded_length: Bound { value: 65536, octets: 8 },
            table: 4096, section: 65536, fields: 1024, string: 16384, block: 262144, frames: 256,
        },
        streams: 8, frame: 16384, output: 262144, controls: 128, settings: 16, frames: 1024,
        wire_bytes: 1 << 20, body: 1 << 20, interim: 4, debug: 128,
    }
}

fn funds() -> Account { Account::new(16 << 20) }

fn raw(kind: u8, flags: u8, id: u32, bytes: &[u8]) -> Vec<u8> {
    let mut data = (bytes.len() as u32).to_be_bytes()[1..].to_vec();
    data.extend_from_slice(&[kind, flags]);
    data.extend_from_slice(&id.to_be_bytes());
    data.extend_from_slice(bytes);
    data
}

fn send(client: &mut Client<'_>, kind: u8, flags: u8, id: u32, bytes: &[u8]) -> Result<Event> {
    client.receive(&mut raw(kind, flags, id, bytes).as_slice(), || false)
}

fn ready(a: &Account) -> Client<'_> {
    let mut c = Client::new(limits(), a, a).unwrap();
    c.take_output();
    assert_eq!(send(&mut c, SETTINGS, 0, 0, &[]), Ok(Event::Settings));
    assert_eq!(c.take_output(), raw(SETTINGS, ACK, 0, &[]));
    c
}

fn field(name: &str, value: &str) -> Field {
    Field { name: name.as_bytes().to_vec(), value: value.as_bytes().to_vec(), form: Form::Never }
}

fn request() -> Vec<Field> {
    vec![field(":method", "GET"), field(":scheme", "https"),
        field(":authority", "example.org"), field(":path", "/resource")]
}

fn setting(key: u16, value: u32) -> Vec<u8> {
    [key.to_be_bytes().as_slice(), &value.to_be_bytes()].concat()
}

#[test]
fn preface_settings_and_partial_input() {
    let a = funds();
    let mut c = Client::new(limits(), &a, &a).unwrap();
    let wire = c.take_output();
    assert_eq!(&wire[..24], b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n");
    let expected = [setting(1, 0), setting(2, 0), setting(3, 0), setting(5, 16384), setting(6, 65536)].concat();
    assert_eq!(wire[24..], raw(SETTINGS, 0, 0, &expected));
    let data = [setting(1, 100), setting(2, 0), setting(77, 123), setting(3, 1),
        setting(3, 2), setting(5, 0xff_ffff), setting(6, 500)].concat();
    let bytes = raw(SETTINGS, 0x80, 0x8000_0000, &data);
    for (i, byte) in bytes.iter().enumerate() {
        let event = c.receive(&mut std::slice::from_ref(byte), || false).unwrap();
        assert_eq!(event, if i + 1 == bytes.len() { Event::Settings } else { Event::NeedInput });
    }
    assert_eq!((c.peer_frame, c.peer_section), (0xff_ffff, 500));
    assert_eq!(c.request(&request(), true, || false), Ok(1));
    assert_eq!(c.request(&request(), true, || false), Ok(3));
    assert_eq!(c.request(&request(), true, || false), Err(Error::Blocked));
    assert_eq!(send(&mut c, SETTINGS, ACK, 0, &[]), Ok(Event::Acknowledged));
    assert!(matches!(send(&mut c, HEADERS, 5, 1, &[32, 136]), Ok(Event::Fields { end: true, .. })));
    assert_eq!(c.request(&request(), true, || false), Ok(5));
    assert_eq!(send(&mut c, SETTINGS, ACK, 0, &[]), Err(Error::Connection(Code::Protocol)));
    let mut c = Client::new(limits(), &a, &a).unwrap();
    assert_eq!(send(&mut c, PING, 0, 0, &[0; 8]), Err(Error::Connection(Code::Protocol)));
}

#[test]
fn frame_round_trips_and_control_rules() {
    let a = funds();
    for (kind, flags, id, payload) in [
        (DATA, 8, 1, vec![1, 65, 0]), (HEADERS, 36, 1, vec![0, 0, 0, 0, 255, 136]),
        (PRIORITY, 0, 3, vec![0; 5]), (RESET, 0, 1, vec![0; 4]), (SETTINGS, 0, 0, setting(2, 0)),
        (PROMISE, 4, 1, vec![0, 0, 0, 2]), (PING, ACK, 0, vec![7; 8]),
        (GOAWAY, 0, 0, vec![0; 8]), (WINDOW, 0, 1, vec![0, 0, 0, 1]),
        (CONTINUATION, 4, 1, vec![136]),
    ] {
        let mut data = Vec::new();
        write(&mut data, kind, flags, id, &payload, 16384, 128).unwrap();
        assert_eq!(data, raw(kind, flags, id, &payload));
        let frame = Reader::default().read(&mut &data[..], 16384, usize::MAX, &mut || false).unwrap();
        assert_eq!(frame, Some(Frame { kind, flags, id, payload }));
    }
    let mut c = ready(&a);
    c.priority(3, 1, true, 256).unwrap();
    let p = [128, 0, 0, 1, 255];
    assert_eq!(send(&mut c, PRIORITY, 0, 3, &p), Ok(Event::Priority {
        id: 3, exclusive: true, dependency: 1, weight: 256,
    }));
    let opaque = [255, 0, 1, 2, 3, 4, 5, 6];
    assert_eq!(send(&mut c, PING, 0, 0, &opaque), Ok(Event::Ping(opaque, false)));
    assert_eq!(c.take_output(), [raw(PING, ACK, 0, &opaque), raw(PRIORITY, 0, 3, &p)].concat());
    assert_eq!(send(&mut c, PING, ACK, 0, &opaque), Ok(Event::Ping(opaque, true)));
    assert!(c.take_output().is_empty());
    assert_eq!(send(&mut c, 99, 255, 0, &[]), Ok(Event::Ignored));
}

#[test]
fn structural_errors_and_reason_codes() {
    let a = funds();
    for raw in 0..=13 { assert_eq!(Code::interpret(raw) as u32, raw); }
    assert_eq!(Code::interpret(u32::MAX), Code::Internal);
    for (kind, flags, id, len, code) in [
        (DATA, 0, 0, 1, Code::Protocol), (HEADERS, 0, 0, 0, Code::Protocol),
        (SETTINGS, 0, 1, 0, Code::Protocol), (SETTINGS, ACK, 0, 6, Code::FrameSize),
        (SETTINGS, 0, 0, 1, Code::FrameSize), (RESET, 0, 1, 3, Code::FrameSize),
        (RESET, 0, 1, 4, Code::Protocol), (WINDOW, 0, 0, 0, Code::FrameSize),
        (WINDOW, 0, 1, 4, Code::Protocol), (GOAWAY, 0, 0, 7, Code::FrameSize),
        (PING, 0, 0, 9, Code::FrameSize), (PING, 0, 3, 8, Code::Protocol),
        (CONTINUATION, 4, 1, 0, Code::Protocol), (PRIORITY, 0, 0, 5, Code::Protocol),
        (PROMISE, 0, 1, 3, Code::FrameSize), (77, 0, 0, 16385, Code::FrameSize),
    ] {
        let mut c = ready(&a);
        assert_eq!(send(&mut c, kind, flags, id, &vec![0; len]), Err(Error::Connection(code)));
        assert_eq!(c.take_output(), raw(GOAWAY, 0, 0, &[0, 0, 0, 0, 0, 0, 0, code as u8]));
        assert_eq!(send(&mut c, SETTINGS, 0, 0, &[]), Err(Error::Closed));
    }
    for (key, value, code) in [(2, 1, Code::Protocol), (2, 2, Code::Protocol),
        (4, MAX + 1, Code::Flow), (5, 16383, Code::Protocol), (5, 0x1000000, Code::Protocol)] {
        assert_eq!(send(&mut ready(&a), SETTINGS, 0, 0, &setting(key, value)), Err(Error::Connection(code)));
    }
    let mut c = ready(&a);
    c.request(&request(), true, || false).unwrap();
    assert_eq!(send(&mut c, PRIORITY, 0, 1, &[0; 4]), Err(Error::Stream(1, Code::FrameSize)));
    assert_eq!(c.settings_timeout(), Err(Error::Connection(Code::SettingsTimeout)));
}

#[test]
fn signed_credit_and_window_errors() {
    let a = funds();
    let mut c = ready(&a);
    c.request(&request(), false, || false).unwrap();
    c.data(1, b"abc", false, || false).unwrap();
    send(&mut c, SETTINGS, 0, 0, &setting(4, 0)).unwrap();
    assert_eq!(c.streams[&1].send, -3);
    assert_eq!(c.data(1, &[], true, || false), Err(Error::Blocked));
    send(&mut c, WINDOW, 0, 1, &3u32.to_be_bytes()).unwrap();
    assert_eq!(c.data(1, &[], true, || false), Err(Error::Blocked));
    send(&mut c, SETTINGS, 0, 0, &setting(4, 1)).unwrap();
    assert_eq!(c.data(1, b"x", false, || false), Err(Error::Blocked));
    send(&mut c, WINDOW, 0, 1, &1u32.to_be_bytes()).unwrap();
    c.data(1, b"xx", false, || false).unwrap();
    assert_eq!(c.send, 65530);
    c.data(1, &[], true, || false).unwrap();
    assert_eq!(c.data(1, b"x", false, || false), Err(Error::Closed));
    for (delta, code) in [(0u32, Code::Protocol), (MAX, Code::Flow)] {
        let mut c = ready(&a);
        c.request(&request(), false, || false).unwrap();
        assert_eq!(send(&mut c, WINDOW, 0, 1, &delta.to_be_bytes()), Err(Error::Stream(1, code)));
        assert_eq!(send(&mut c, WINDOW, 0, 0, &delta.to_be_bytes()), Err(Error::Connection(code)));
    }
    let mut c = ready(&a);
    c.request(&request(), false, || false).unwrap();
    send(&mut c, WINDOW, 0, 1, &1u32.to_be_bytes()).unwrap();
    assert_eq!(send(&mut c, SETTINGS, 0, 0, &setting(4, MAX)), Err(Error::Connection(Code::Flow)));
}

#[test]
fn fragmented_response_padding_and_trailers() {
    let a = funds();
    let mut c = ready(&a);
    c.request(&request(), true, || false).unwrap();
    let start = [1, 128, 0, 0, 0, 42, 136, 15, 0];
    assert_eq!(send(&mut c, HEADERS, 40, 1, &start), Ok(Event::Ignored));
    assert!(matches!(send(&mut c, CONTINUATION, 4, 1, &[13, 1, b'2']),
        Ok(Event::Fields { status: Some(200), .. })));
    assert_eq!(send(&mut c, DATA, PADDED, 1, &[2, 65, 66, 0, 0]),
        Ok(Event::Data { id: 1, bytes: b"AB".to_vec(), charged: 5, end: false }));
    assert_eq!((c.receive, c.streams[&1].receive), (65530, 65530));
    c.grant(0, 5).unwrap();
    c.grant(1, 5).unwrap();
    assert_eq!(send(&mut c, HEADERS, END_STREAM, 1, &[]), Ok(Event::Ignored));
    assert!(c.streams.contains_key(&1));
    assert!(matches!(send(&mut c, CONTINUATION, END_HEADERS, 1, &[0, 1, b'x', 0]),
        Ok(Event::Fields { status: None, end: true, .. })));
    assert!(c.streams.is_empty());
    assert_eq!(c.finish(), Ok(()));
}

#[test]
fn continuation_lock_and_compression_failures() {
    let a = funds();
    for (kind, id) in [(PING, 0), (CONTINUATION, 3), (99, 1), (RESET, 1)] {
        let mut c = ready(&a);
        c.request(&request(), true, || false).unwrap();
        send(&mut c, HEADERS, 1, 1, &[136]).unwrap();
        assert_eq!(send(&mut c, kind, 0, id, &[]), Err(Error::Connection(Code::Protocol)));
    }
    let mut c = ready(&a);
    c.request(&request(), true, || false).unwrap();
    send(&mut c, SETTINGS, ACK, 0, &[]).unwrap();
    assert_eq!(send(&mut c, HEADERS, 4, 1, &[136]), Err(Error::Connection(Code::Compression)));
    let mut c = ready(&a);
    c.request(&request(), true, || false).unwrap();
    assert_eq!(send(&mut c, HEADERS, 12, 1, &[2, 0]), Err(Error::Connection(Code::Protocol)));
}

#[test]
fn reset_drain_and_goaway() {
    let a = funds();
    let mut c = ready(&a);
    for _ in 0..3 { c.request(&request(), true, || false).unwrap(); }
    c.reset(1, Code::Cancel).unwrap();
    assert_eq!(send(&mut c, HEADERS, 4, 1, &[72, 3, 50, 48, 48]), Ok(Event::Ignored));
    assert_eq!(send(&mut c, DATA, 1, 1, b"late"), Ok(Event::DiscardedData(4)));
    assert_eq!(c.receive, 65531);
    assert!(matches!(send(&mut c, HEADERS, 5, 3, &[190]), Ok(Event::Fields { status: Some(200), .. })));
    assert_eq!(send(&mut c, WINDOW, 0, 1, &1u32.to_be_bytes()), Ok(Event::Ignored));
    assert_eq!(send(&mut c, RESET, 0, 1, &[0; 4]), Ok(Event::Ignored));
    assert_eq!(send(&mut c, GOAWAY, 0, 0, &[128, 0, 0, 3, 0, 0, 0, 99, 42]),
        Ok(Event::GoAway { last: 3, code: 99, debug: vec![42] }));
    assert!(!c.streams.contains_key(&5));
    assert_eq!(c.request(&request(), true, || false), Err(Error::Closed));
    assert_eq!(send(&mut c, GOAWAY, 0, 0, &[0, 0, 0, 5, 0, 0, 0, 0]), Err(Error::Connection(Code::Protocol)));
}

#[test]
fn refuse_push_before_and_after_ack() {
    let a = funds();
    let mut c = ready(&a);
    c.request(&request(), true, || false).unwrap();
    c.take_output();
    let mut data = vec![0, 0, 0, 2, 130, 135, 132, 65, 11];
    data.extend_from_slice(b"example.org");
    send(&mut c, PROMISE, 0, 1, &data).unwrap();
    assert_eq!(send(&mut c, CONTINUATION, 4, 1, &[]), Ok(Event::RefusedPush(2)));
    assert_eq!(c.take_output(), raw(RESET, 0, 2, &8u32.to_be_bytes()));
    assert_eq!(send(&mut c, PROMISE, 4, 1, &[0, 0, 0, 4, 130]), Ok(Event::RefusedPush(4)));
    assert_eq!(c.take_output(), raw(RESET, 0, 4, &1u32.to_be_bytes()));
    send(&mut c, SETTINGS, ACK, 0, &[]).unwrap();
    assert_eq!(send(&mut c, PROMISE, 4, 1, &[0, 0, 0, 6]), Err(Error::Connection(Code::Protocol)));
}

#[test]
fn request_response_validation_and_connect() {
    let a = funds();
    let mut c = ready(&a);
    for extra in [field("Host", "a"), field("connection", "close"), field("te", "gzip"),
        field("x", " a"), field("x", "a\n"), field(":path", "/"), field("host", "other.test"),
        field("x:y", "a"), field("content-length", "-1")] {
        let mut fields = request();
        fields.push(extra);
        assert_eq!(c.request(&fields, true, || false), Err(Error::Invalid));
    }
    let mut bad = request();
    bad.swap(0, 1);
    bad.insert(2, field("x", "y"));
    assert_eq!(c.request(&bad, true, || false), Err(Error::Invalid));
    let connect = [field(":method", "CONNECT"), field(":authority", "example.org:443")];
    let id = c.request(&connect, false, || false).unwrap();
    send(&mut c, HEADERS, 4, id, &[136]).unwrap();
    send(&mut c, DATA, 0, id, &[255]).unwrap();
    assert_eq!(send(&mut c, HEADERS, 5, id, &[]), Err(Error::Stream(id, Code::Protocol)));
    for bytes in [&[130][..], &[136, 136], &[8, 3, 49, 48, 49], &[136, 0, 1, 88, 0],
        &[136, 15, 13, 1, 49], &[136, 0, 1, 120, 1, 10]] {
        let id = c.request(&request(), true, || false).unwrap();
        assert_eq!(send(&mut c, HEADERS, 5, id, bytes), Err(Error::Stream(id, Code::Protocol)));
    }
}

#[test]
fn interim_early_response_and_body_length() {
    let a = funds();
    let mut c = ready(&a);
    let mut fields = request();
    fields.push(field("content-length", "3"));
    let id = c.request(&fields, false, || false).unwrap();
    assert_eq!(c.data(id, b"x", true, || false), Err(Error::Invalid));
    let early = [8, 3, 49, 48, 51];
    send(&mut c, HEADERS, 4, id, &early).unwrap();
    send(&mut c, HEADERS, 5, id, &[136]).unwrap();
    assert_eq!(send(&mut c, RESET, 0, id, &[0; 4]), Ok(Event::Reset(id, 0)));
    assert_eq!(c.data(id, b"abc", true, || false), Err(Error::Closed));
    let id = c.request(&request(), false, || false).unwrap();
    send(&mut c, HEADERS, 5, id, &[136]).unwrap();
    assert_eq!(send(&mut c, DATA, 1, id, &[]), Err(Error::Stream(id, Code::StreamClosed)));
    let id = c.request(&request(), true, || false).unwrap();
    assert_eq!(send(&mut c, HEADERS, 5, id, &early), Err(Error::Stream(id, Code::Protocol)));
    let id = c.request(&request(), true, || false).unwrap();
    send(&mut c, HEADERS, 4, id, &[136]).unwrap();
    assert_eq!(send(&mut c, HEADERS, 4, id, &[]), Err(Error::Stream(id, Code::Protocol)));
}

#[test]
fn outbound_fragments_and_backpressure() {
    let a = funds();
    let mut c = ready(&a);
    let mut fields = request();
    fields.push(field("x", &"a".repeat(16384)));
    c.request(&fields, false, || false).unwrap();
    let out = c.take_output();
    let mut bytes = &out[..];
    let mut reader = Reader::default();
    let first = reader.read(&mut bytes, 16384, usize::MAX, &mut || false).unwrap().unwrap();
    let second = reader.read(&mut bytes, 16384, usize::MAX, &mut || false).unwrap().unwrap();
    assert_eq!((first.kind, first.flags, second.kind, second.flags), (HEADERS, 0, CONTINUATION, 4));
    assert!(bytes.is_empty());
    let mut decoder = hpack::Decoder::new(limits().compression, &a, &a).unwrap();
    let decoded = [first.payload, second.payload].concat();
    assert_eq!(decoder.decode(&decoded, 2).unwrap(), fields);
    c.trailers(1, &[field("digest", "abc")], || false).unwrap();
    assert_eq!(c.take_output()[4], 5);
    let mut c = ready(&a);
    c.limits.output = 16;
    assert_eq!(c.ping([0; 8]), Err(Error::Output));
    assert_eq!(send(&mut c, PING, 0, 0, &[0; 8]), Err(Error::Connection(Code::Calm)));
}

#[test]
fn limits_refusals_and_cancellation() {
    let a = funds();
    let mut c = ready(&a);
    c.limits.controls = 1;
    send(&mut c, PING, ACK, 0, &[0; 8]).unwrap();
    assert_eq!(send(&mut c, 0xee, 0, 0, &[]), Err(Error::Connection(Code::Calm)));
    drop(c);
    let mut c = ready(&a);
    c.limits.settings = 0;
    assert_eq!(send(&mut c, SETTINGS, 0, 0, &setting(1, 1)), Err(Error::Connection(Code::Calm)));
    drop(c);
    let mut c = ready(&a);
    c.limits.compression.frames = 1;
    c.request(&request(), true, || false).unwrap();
    send(&mut c, HEADERS, 0, 1, &[]).unwrap();
    assert_eq!(send(&mut c, CONTINUATION, 4, 1, &[136]), Err(Error::Connection(Code::Calm)));
    drop(c);
    let mut c = ready(&a);
    assert_eq!(c.request(&request(), true, || true), Err(Error::Cancelled));
    assert!(c.take_output().is_empty());
    assert_eq!(c.receive(&mut &[][..], || true), Err(Error::Cancelled));
    assert_eq!(c.finish(), Err(Error::Closed));
    drop(c);
    let mut c = ready(&a);
    c.receive(&mut &[0, 0][..], || false).unwrap();
    assert_eq!(c.finish(), Err(Error::Truncated));
    drop(c);
    let mut c = ready(&a);
    send(&mut c, SETTINGS, 0, 0, &setting(6, 1)).unwrap();
    assert_eq!(c.request(&request(), true, || false), Err(Error::Limit));
}

#[test]
fn excessive_data_and_discarded_compression() {
    let a = funds();
    for stream_only in [false, true] {
        let mut c = ready(&a);
        c.request(&request(), true, || false).unwrap();
        send(&mut c, HEADERS, 4, 1, &[136]).unwrap();
        if stream_only { c.grant(0, 1).unwrap(); }
        for _ in 0..3 { send(&mut c, DATA, 0, 1, &[1; 16384]).unwrap(); }
        assert_eq!(send(&mut c, DATA, 0, 1, &[1; 16384]), Err(if stream_only {
            Error::Stream(1, Code::Flow)
        } else { Error::Connection(Code::Flow) }));
    }
    let mut c = ready(&a);
    c.request(&request(), true, || false).unwrap();
    c.reset(1, Code::Cancel).unwrap();
    assert_eq!(send(&mut c, HEADERS, 4, 1, &[128]), Err(Error::Connection(Code::Compression)));
}

#[test]
fn simple_exchange_from_rfc_9113() {
    let a = funds();
    let mut c = ready(&a);
    let mut fields = request();
    fields.extend([field("host", "example.org"), field("accept", "image/jpeg")]);
    let id = c.request(&fields, true, || false).unwrap();
    let out = c.take_output();
    assert_eq!(&out[3..9], &[HEADERS, 5, 0, 0, 0, 1]);
    let mut decoder = hpack::Decoder::new(limits().compression, &a, &a).unwrap();
    assert_eq!(decoder.decode(&out[9..], 1).unwrap(), fields);
    let mut response = vec![139, 15, 19, 7];
    response.extend_from_slice(b"\"xyzzy\"");
    response.extend_from_slice(&[15, 21, 15]);
    response.extend_from_slice(b"Thu, 23 Jan ...");
    let event = send(&mut c, HEADERS, 5, id, &response).unwrap();
    let Event::Fields { fields, status: Some(304), end: true, .. } = event else { panic!() };
    assert_eq!(fields[1].name, b"etag");
    assert_eq!(fields[1].value, b"\"xyzzy\"");
    assert_eq!(fields[2].name, b"expires");
    assert_eq!(c.finish(), Ok(()));
}

#[test]
fn bounded_admission_and_closed_errors() {
    let a = funds();
    assert!(matches!(Client::new(limits(), &Account::new(0), &a), Err(Error::Limit)));
    let mut c = ready(&a);
    c.limits.wire_bytes = 12;
    let mut input = &[0, 0, 4, WINDOW, 0, 0, 0, 0, 0][..];
    assert_eq!(c.receive(&mut input, || false), Err(Error::Connection(Code::Calm)));
    let mut c = ready(&a);
    c.request(&request(), true, || false).unwrap();
    send(&mut c, SETTINGS, 0, 0, &setting(3, 0)).unwrap();
    assert_eq!(c.request(&request(), true, || false), Err(Error::Blocked));
    send(&mut c, HEADERS, 5, 1, &[136]).unwrap();
    assert_eq!(send(&mut c, WINDOW, 0, 1, &[0; 4]), Err(Error::Connection(Code::Protocol)));
    let mut c = ready(&a);
    assert_eq!(send(&mut c, PRIORITY, 0, 5, &[]), Err(Error::Connection(Code::FrameSize)));
    let mut c = ready(&a);
    for path in ["/bad%0", "/a%zz", "/hello world", "/#frag", "/x|y"] {
        let mut fields = request();
        fields[3] = field(":path", path);
        assert_eq!(c.request(&fields, true, || false), Err(Error::Invalid));
    }
}
