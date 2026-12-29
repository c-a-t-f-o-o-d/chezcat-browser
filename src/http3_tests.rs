use super::*;
use message::{inspect, Direction, Event, Message, Method, Section};
const L: Limits = Limits {
    bytes: 8192,
    frames: 20,
    settings: 10,
    fields: 20,
    section_bytes: 4096,
    content: 1024,
    pushes: 3,
};
const C: Cancel = &|| false;
const Q: qpack::Limits = qpack::Limits {
    capacity: 128,
    blocked: 1,
    outstanding: 8,
    fields: 20,
    section_bytes: 4096,
    wire_bytes: 8192,
    string_bytes: 1000,
    instructions: 64,
};
fn field(n: &str, v: &str) -> Field {
    Field::new(n.as_bytes(), v.as_bytes())
}
fn request() -> Vec<Field> {
    vec![
        field(":method", "GET"),
        field(":scheme", "https"),
        field(":path", "/"),
        field(":authority", "example.com"),
    ]
}
fn response(method: Method) -> Message {
    Message::new(
        0,
        Direction::Response {
            method,
            pushed: false,
        },
        L,
    )
    .unwrap()
}
#[test]
fn frame_layouts() {
    let mut bytes = vec![];
    let all = [
        Frame::Data(b"x"),
        Frame::Headers(b"ab"),
        Frame::CancelPush(0),
        Frame::Settings(Settings::from([(1, 100), (6, 30), (7, 3)])),
        Frame::PushPromise(1, b"hi"),
        Frame::Goaway(quic::MAX - 3),
        Frame::MaxPushId(30),
        Frame::Unknown(33, b"xyz"),
    ];
    for f in &all {
        let b = write(f, L, C).unwrap();
        for i in 1..b.len() {
            assert_eq!(next(&b[..i], false, L, C), Ok(None));
            assert_eq!(next(&b[..i], true, L, C), Err(Connection(FrameError)))
        }
        bytes.extend(b)
    }
    assert_eq!(frames(&bytes, L, C).unwrap(), all);
    assert_eq!(
        frames(&[64, 0, 64, 1, 7], L, C).unwrap(),
        [Frame::Data(&[7])]
    );
    for tag in [2, 6, 8, 9] {
        assert_eq!(frames(&[tag, 0], L, C), Err(Connection(FrameUnexpected)))
    }
    for b in [
        &[7, 2, 1, 0][..],
        &[13, 0],
        &[5, 0],
        &[4, 1, 1],
        &[3, 1, 64],
    ] {
        assert_eq!(frames(b, L, C), Err(Connection(FrameError)))
    }
    assert_eq!(frames(&bytes, Limits { frames: 1, ..L }, C), Err(Limit));
    assert_eq!(frames(&bytes, L, &|| true), Err(Cancelled));
    assert_eq!(
        write(&Frame::Goaway(quic::MAX + 1), L, C),
        Err(Connection(IdError))
    );
}
#[test]
fn settings_rules() {
    for id in [0, 2, 3, 4, 5] {
        assert_eq!(frames(&[4, 2, id, 0], L, C), Err(Connection(SettingsError)));
        assert_eq!(
            write(&Frame::Settings(Settings::from([(id.into(), 0)])), L, C),
            Err(Connection(SettingsError))
        )
    }
    for id in [1, 6, 7, 12, 33] {
        assert_eq!(
            frames(&[4, 4, id, 0, id, 1], L, C),
            Err(Connection(SettingsError))
        )
    }
    assert_eq!(
        strict_settings(&[33, 0], L, C),
        Err(Connection(SettingsError))
    );
    let b = [4, 6, 33, 9, 6, 32, 29, 1];
    let s = frames(&b, L, C).unwrap();
    let mut state = ConnectionState::default();
    state.open(Role::Server, Uni::Control, L).unwrap();
    assert_eq!(
        state.control(Role::Server, &Frame::Goaway(0), L, C),
        Err(Connection(MissingSettings))
    );
    state.control(Role::Server, &s[0], L, C).unwrap();
    assert_eq!(
        state.settings(Role::Server),
        Some(&Settings::from([(6, 32)]))
    );
    assert_eq!(
        state.control(Role::Server, &s[0], L, C),
        Err(Connection(FrameUnexpected))
    );
    assert_eq!(
        state.control(Role::Server, &Frame::Data(&[]), L, C),
        Err(Connection(FrameUnexpected))
    );
}
fn connection() -> ConnectionState {
    let mut s = ConnectionState::default();
    for sender in [Role::Client, Role::Server] {
        s.open(sender, Uni::Control, L).unwrap();
        s.control(sender, &Frame::Settings(Settings::new()), L, C)
            .unwrap()
    }
    s
}
#[test]
fn streams_and_goaway() {
    let mut s = connection();
    for u in [
        Uni::Control,
        Uni::Encoder,
        Uni::Decoder,
        Uni::Push(1025),
        Uni::Ignore(64),
    ] {
        let b = u.write(L).unwrap();
        assert_eq!(Uni::read(&b), Ok((u, b.len())))
    }
    for u in [Uni::Encoder, Uni::Decoder] {
        s.open(Role::Server, u, L).unwrap();
        assert_eq!(u.close(), Err(Connection(ClosedCriticalStream)));
        assert_eq!(s.open(Role::Server, u, L), Err(Connection(StreamCreation)))
    }
    assert_eq!(request_stream(1), Err(Connection(StreamCreation)));
    assert_eq!(
        s.open(Role::Client, Uni::Push(1), L),
        Err(Connection(StreamCreation))
    );
    assert_eq!(
        s.open(Role::Server, Uni::Push(1), L),
        Err(Connection(IdError))
    );
    assert_eq!(
        s.control(Role::Server, &Frame::MaxPushId(3), L, C),
        Err(Connection(FrameUnexpected))
    );
    s.control(Role::Client, &Frame::MaxPushId(3), L, C).unwrap();
    assert_eq!(
        s.control(Role::Client, &Frame::MaxPushId(1), L, C),
        Err(Connection(IdError))
    );
    s.open(Role::Server, Uni::Push(1), L).unwrap();
    assert_eq!(
        s.open(Role::Server, Uni::Push(1), L),
        Err(Connection(IdError))
    );
    assert_eq!(
        s.control(Role::Client, &Frame::CancelPush(1), L, C),
        Err(Connection(IdError))
    );
    s.promise(1, &request(), L, C).unwrap();
    s.control(Role::Client, &Frame::CancelPush(1), L, C)
        .unwrap();
    let mut other = request();
    other[2] = field(":path", "/other");
    assert_eq!(s.promise(1, &other, L, C), Err(Connection(GeneralProtocol)));
    for n in [quic::MAX - 3, 12, 12, 8] {
        s.control(Role::Server, &Frame::Goaway(n), L, C).unwrap()
    }
    for n in [12, 1] {
        assert_eq!(
            s.control(Role::Server, &Frame::Goaway(n), L, C),
            Err(Connection(IdError))
        )
    }
    assert!(!s.may_initiate(Role::Client));
    assert_eq!(s.rejected(Role::Client, 8), Ok(true));
    assert_eq!(s.rejected(Role::Client, 4), Ok(false));
    s.control(Role::Client, &Frame::Goaway(3), L, C).unwrap();
    assert_eq!(s.rejected(Role::Server, 3), Ok(true));
    for n in (256..=272).chain(512..=514) {
        assert_eq!(Code::from_wire(n).unwrap() as u64, n)
    }
    assert_eq!(Code::from_wire(0xdead), None)
}
#[test]
fn request_validation() {
    let bad = Err(Stream(MessageError));
    for i in 0..4 {
        let mut v = request();
        v.remove(i);
        assert_eq!(inspect(Section::Request, &v, L, C), bad)
    }
    for (i, x) in [
        (0, "bad method"),
        (1, "2https"),
        (2, ""),
        (2, "/bad%0"),
        (2, "*"),
        (3, "a@b"),
        (3, "[]"),
        (3, "x:99999"),
    ] {
        let mut v = request();
        v[i].value = x.as_bytes().to_vec();
        assert_eq!(inspect(Section::Request, &v, L, C), bad)
    }
    let mut v = request();
    v.pop();
    v.push(field("host", "example.com"));
    v.push(field("te", "trailers"));
    assert!(inspect(Section::Request, &v, L, C).is_ok());
    let mut v = request();
    v.push(field("x", "a"));
    v.push(field(":authority", "x"));
    assert_eq!(inspect(Section::Request, &v, L, C), bad);
    for (name, value) in [
        (":path", "/"),
        (":status", "200"),
        (":protocol", "a"),
        ("host", "other"),
        ("Bad", "a"),
        ("bad name", "v"),
        ("x", "a\rb"),
        ("x", " a"),
        ("x", "a\t"),
        ("x", "a\0b"),
        ("te", "gzip"),
        ("transfer-encoding", "chunked"),
        ("connection", "a"),
        ("proxy-connection", "a"),
        ("keep-alive", "a"),
        ("upgrade", "a"),
        ("content-length", "-1"),
        ("content-length", "1, 1"),
        ("content-length", "18446744073709551616"),
    ] {
        let mut v = request();
        v.push(field(name, value));
        assert_eq!(inspect(Section::Request, &v, L, C), bad, "{name}")
    }
    let mut v = request();
    v[0] = field(":method", "OPTIONS");
    v[2] = field(":path", "*");
    assert!(inspect(Section::Request, &v, L, C).is_ok());
    let mut v = request();
    v.push(field("content-length", "1"));
    v.push(field("content-length", "1"));
    assert_eq!(inspect(Section::Request, &v, L, C), bad);
    assert_eq!(
        inspect(Section::Trailers, &[field(":path", "/")], L, C),
        bad
    );
    assert_eq!(
        inspect(
            Section::Request,
            &request(),
            Limits {
                section_bytes: 32,
                ..L
            },
            C
        ),
        Err(Limit)
    )
}
#[test]
fn connect_and_status() {
    let connect = [
        field(":method", "CONNECT"),
        field(":authority", "[::1]:443"),
    ];
    assert_eq!(
        inspect(Section::Request, &connect, L, C).unwrap().method,
        Some(Method::Connect)
    );
    for authority in ["x", "x:", "x:0", "x:-1", "[broken:443"] {
        assert_eq!(
            inspect(
                Section::Request,
                &[connect[0].clone(), field(":authority", authority)],
                L,
                C
            ),
            Err(Stream(MessageError))
        )
    }
    let mut bad = connect.to_vec();
    bad.push(field(":path", "/"));
    assert_eq!(
        inspect(Section::Request, &bad, L, C),
        Err(Stream(MessageError))
    );
    for status in ["101", "0", "099", "60x", "600", "2000"] {
        assert_eq!(
            inspect(Section::Response, &[field(":status", status)], L, C),
            Err(Stream(MessageError))
        )
    }
    for fields in [
        vec![],
        vec![field(":method", "GET")],
        vec![field(":status", "200"), field(":status", "200")],
        vec![field(":status", "200"), field("te", "trailers")],
    ] {
        assert_eq!(
            inspect(Section::Response, &fields, L, C),
            Err(Stream(MessageError))
        )
    }
    let mut m = response(Method::Connect);
    m.fields(&[field(":status", "200")], C).unwrap();
    m.data(90).unwrap();
    assert_eq!(m.fields(&[], C), Err(Connection(FrameUnexpected)));
    assert_eq!(m.finish(), Ok(90))
}
#[test]
fn lengths_and_order() {
    let mut m = response(Method::Other);
    let info = [field(":status", "103")];
    m.fields(&info, C).unwrap();
    assert_eq!(m.data(1), Err(Connection(FrameUnexpected)));
    let main = [field(":status", "200"), field("content-length", "3")];
    m.fields(&main, C).unwrap();
    m.data(1).unwrap();
    assert_eq!(m.data(3), Err(Stream(MessageError)));
    assert_eq!(m.finish(), Err(Stream(MessageError)));
    m.data(2).unwrap();
    m.fields(&[field("x-check", "ok")], C).unwrap();
    assert_eq!(m.data(0), Err(Connection(FrameUnexpected)));
    assert_eq!(m.fields(&[], C), Err(Connection(FrameUnexpected)));
    assert_eq!(m.finish(), Ok(3));
    for (method, status) in [(Method::Head, "200"), (Method::Other, "304")] {
        let mut m = response(method);
        m.fields(
            &[field(":status", status), field("content-length", "9999")],
            C,
        )
        .unwrap();
        assert_eq!(m.data(1), Err(Stream(MessageError)));
        assert_eq!(m.finish(), Ok(0))
    }
    for (method, status) in [
        (Method::Connect, "200"),
        (Method::Other, "103"),
        (Method::Other, "204"),
    ] {
        assert_eq!(
            response(method).fields(&[field(":status", status), field("content-length", "0")], C),
            Err(Stream(MessageError))
        )
    }
    assert_eq!(
        Message::new(0, Direction::Request, L).unwrap().finish(),
        Err(Stream(RequestIncomplete))
    );
    assert_eq!(response(Method::Other).finish(), Err(Stream(MessageError)))
}
#[test]
fn compressed_exchange() {
    let mut e = qpack::Encoder::new(Q);
    let mut d = qpack::Decoder::new(Q);
    let mut state = connection();
    let mut instructions = e.command(qpack::Command::Capacity(128), false, C).unwrap();
    instructions.extend(
        e.command(
            qpack::Command::InsertName {
                fixed: true,
                n: 0,
                value: b"example.com".to_vec(),
            },
            true,
            C,
        )
        .unwrap(),
    );
    let b = e.section(4, 0, &request(), true, C).unwrap();
    let wire = write(&Frame::Headers(&b), L, C).unwrap();
    let mut msg = Message::new(4, Direction::Request, L).unwrap();
    let h = &frames(&wire, L, C).unwrap()[0];
    assert_eq!(msg.accept(h, &mut d, &mut state, C), Ok(Event::Blocked));
    assert_eq!(msg.resume(&mut d, &mut state, C), Ok(Event::Blocked));
    d.instructions(&instructions, C).unwrap();
    let ack = vec![0x84];
    assert_eq!(
        msg.resume(&mut d, &mut state, C),
        Ok(Event::Fields {
            kind: Section::Request,
            meta: inspect(Section::Request, &request(), L, C).unwrap(),
            decoded: qpack::Decoded {
                fields: request(),
                feedback: ack.clone()
            }
        })
    );
    e.feedback(&ack, C).unwrap();
    assert_eq!(
        msg.accept(&Frame::Unknown(33, b""), &mut d, &mut state, C),
        Ok(Event::Ignored)
    );
    assert_eq!(
        msg.accept(&Frame::Data(b"data"), &mut d, &mut state, C),
        Ok(Event::Data(4))
    );
    assert_eq!(msg.finish(), Ok(4));
    let mut r = response(Method::Other);
    assert_eq!(
        r.accept(&Frame::Headers(&[0, 0, 128]), &mut d, &mut state, C),
        Err(Connection(DecompressionFailed))
    );
    assert_eq!(
        r.accept(&Frame::Goaway(0), &mut d, &mut state, C),
        Err(Connection(FrameUnexpected))
    );
    state
        .control(Role::Client, &Frame::MaxPushId(2), L, C)
        .unwrap();
    let promise = e.section(0, 1, &request(), true, C).unwrap();
    assert!(matches!(
        r.accept(&Frame::PushPromise(1, &promise), &mut d, &mut state, C),
        Ok(Event::Promise { push: 1, .. })
    ));
    assert_eq!(
        r.accept(&Frame::Headers(&promise), &mut d, &mut state, C),
        Err(Stream(MessageError))
    );
    assert_eq!(r.take_rejected_feedback(), [128]);
}
#[test]
fn outbound_headers() {
    let cfg = message::Encoding {
        stream: 0,
        base: 0,
        huffman: true,
    };
    let mut e = qpack::Encoder::new(Q);
    let mut d = qpack::Decoder::new(Q);
    let f = request();
    assert_eq!(
        cfg.headers(Section::Response, &f, &mut e, L, C),
        Err(Stream(MessageError))
    );
    assert_eq!(
        cfg.headers(Section::Request, &f, &mut e, Limits { bytes: 2, ..L }, C),
        Err(Limit)
    );
    assert_eq!(
        cfg.headers(Section::Request, &f, &mut e, L, &|| true),
        Err(Cancelled)
    );
    let b = cfg.headers(Section::Request, &f, &mut e, L, C).unwrap();
    let mut m = Message::new(0, Direction::Request, L).unwrap();
    let h = &frames(&b, L, C).unwrap()[0];
    let v = m.accept(h, &mut d, &mut connection(), C).unwrap();
    assert!(matches!(v,Event::Fields{decoded,..} if decoded.fields==f));
    assert_eq!(m.finish(), Ok(0))
}
