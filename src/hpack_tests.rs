#![allow(dead_code)] // Not connected to the HTTP connection yet.

use super::*;
use Form::*;

fn limits() -> Limits {
    let bound = Bound { value: u32::MAX as u64, octets: 8 };
    Limits {
        field_index: bound, name_index: bound, table_update: bound,
        encoded_length: Bound { value: 65536, octets: 8 },
        table: 4096, section: 65536, string: 16384,
        fields: 1024, block: 262144, frames: 256,
    }
}

fn funds() -> Account {
    Account::new(16 * 1024 * 1024)
}

fn decoder(a: &Account) -> Decoder<'_> {
    Decoder::new(limits(), a, a).unwrap()
}

fn encoder(a: &Account) -> Encoder<'_> {
    Encoder::new(limits(), a, a).unwrap()
}

fn field(name: &str, value: &str, form: Form) -> Field {
    Field { name: name.as_bytes().to_vec(), value: value.as_bytes().to_vec(), form }
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn check(e: &mut Encoder<'_>, d: &mut Decoder<'_>, fields: &[Field], wire: &str, coded: bool) {
    let bytes = hex(wire);
    assert_eq!(e.encode(fields, coded).unwrap(), bytes);
    assert_eq!(d.decode(&bytes, 1).unwrap(), fields);
    assert_eq!(e.table.entries, d.table.entries);
    assert_eq!(e.table.size, d.table.size);
}

#[test]
fn appendix_c_integers_and_fields() {
    let a = funds();
    for (width, n, wire) in [(5, 10, "0a"), (5, 1337, "1f9a0a"), (8, 42, "2a")] {
        let mut bytes = Vec::new();
        write_integer(&mut bytes, 0, width, n, limits().field_index).unwrap();
        assert_eq!(bytes, hex(wire));
        assert_eq!(integer(&mut &bytes[..], width, limits().field_index), Ok(n));
    }
    for (name, value, form, wire) in [
        ("custom-key", "custom-header", Incremental, "400a637573746f6d2d6b65790d637573746f6d2d686561646572"),
        (":path", "/sample/path", Without, "040c2f73616d706c652f70617468"),
        ("password", "secret", Never, "100870617373776f726406736563726574"),
        (":method", "GET", Indexed, "82"),
    ] {
        check(&mut encoder(&a), &mut decoder(&a), &[field(name, value, form)], wire, false);
    }
}

#[test]
fn appendix_c_requests() {
    let a = funds();
    for (coded, wires) in [
        (false, ["828684410f7777772e6578616d706c652e636f6d",
            "828684be58086e6f2d6361636865",
            "828785bf400a637573746f6d2d6b65790c637573746f6d2d76616c7565"]),
        (true, ["828684418cf1e3c2e5f23a6ba0ab90f4ff",
            "828684be5886a8eb10649cbf",
            "828785bf408825a849e95ba97d7f8925a849e95bb8e8b4bf"]),
    ] {
        let (mut e, mut d) = (encoder(&a), decoder(&a));
        let mut fields = vec![field(":method", "GET", Indexed), field(":scheme", "http", Indexed),
            field(":path", "/", Indexed), field(":authority", "www.example.com", Incremental)];
        check(&mut e, &mut d, &fields, wires[0], coded);
        fields[3].form = Indexed;
        fields.push(field("cache-control", "no-cache", Incremental));
        check(&mut e, &mut d, &fields, wires[1], coded);
        fields[1] = field(":scheme", "https", Indexed);
        fields[2] = field(":path", "/index.html", Indexed);
        fields[4] = field("custom-key", "custom-value", Incremental);
        check(&mut e, &mut d, &fields, wires[2], coded);
        assert_eq!(d.table.size, 164);
    }
}

#[test]
fn appendix_c_responses() {
    let a = funds();
    for (coded, wires) in [
        (false, ["4803333032580770726976617465611d4d6f6e2c203231204f637420323031332032303a\
                31333a323120474d546e1768747470733a2f2f7777772e6578616d706c652e636f6d",
            "4803333037c1c0bf",
            "88c1611d4d6f6e2c203231204f637420323031332032303a31333a323220474d54c05a04\
                677a69707738666f6f3d4153444a4b48514b425a584f5157454f50495541585157454f49\
                553b206d61782d6167653d333630303b2076657273696f6e3d31"]),
        (true, ["488264025885aec3771a4b6196d07abe941054d444a8200595040b8166e082a62d1bff6e\
                919d29ad171863c78f0b97c8e9ae82ae43d3",
            "4883640effc1c0bf",
            "88c16196d07abe941054d444a8200595040b8166e084a62d1bffc05a839bd9ab77ad94e7\
                821dd7f2e6c7b335dfdfcd5b3960d5af27087f3672c1ab270fb5291f9587316065c003ed\
                4ee5b1063d5007"]),
    ] {
        let l = Limits { table: 256, ..limits() };
        let mut e = Encoder::new(l, &a, &a).unwrap();
        let mut d = Decoder::new(l, &a, &a).unwrap();
        let mut fields = vec![field(":status", "302", Incremental),
            field("cache-control", "private", Incremental),
            field("date", "Mon, 21 Oct 2013 20:13:21 GMT", Incremental),
            field("location", "https://www.example.com", Incremental)];
        check(&mut e, &mut d, &fields, wires[0], coded);
        assert_eq!(d.table.size, 222);
        fields[0] = field(":status", "307", Incremental);
        for f in &mut fields[1..] {
            f.form = Indexed;
        }
        check(&mut e, &mut d, &fields, wires[1], coded);
        fields[0] = field(":status", "200", Indexed);
        fields[2] = field("date", "Mon, 21 Oct 2013 20:13:22 GMT", Incremental);
        fields.push(field("content-encoding", "gzip", Incremental));
        fields.push(field("set-cookie",
            "foo=ASDJKHQKBZXOQWEOPIUAXQWEOIU; max-age=3600; version=1", Incremental));
        check(&mut e, &mut d, &fields, wires[2], coded);
        assert_eq!(d.table.size, 215);
    }
}

#[test]
fn integer_boundaries() {
    let bound = Bound { value: 65536, octets: 8 };
    for width in 1..=8 {
        let p = (1u64 << width) - 1;
        for n in [p - 1, p, p + 1, 65535, 65536] {
            let mut bytes = Vec::new();
            write_integer(&mut bytes, 0, width, n, bound).unwrap();
            assert_eq!(integer(&mut &bytes[..], width, bound), Ok(n));
            if n == p {
                assert_eq!(bytes, [p as u8, 0]);
            }
        }
        for len in 7..=9 {
            let mut bytes = vec![128; len];
            bytes[0] = p as u8;
            bytes[len - 1] = 0;
            assert_eq!(integer(&mut &bytes[..], width, bound),
                if len > 8 { Err(Error::IntegerOctets) } else { Ok(p) });
        }
        let wide = Bound { value: u64::MAX, octets: usize::MAX };
        let mut bytes = Vec::new();
        write_integer(&mut bytes, 0, width, 65537, wide).unwrap();
        assert_eq!(integer(&mut &bytes[..], width, bound), Err(Error::IntegerValue));
        bytes.clear();
        write_integer(&mut bytes, 0, width, u64::MAX, wide).unwrap();
        assert_eq!(integer(&mut &bytes[..], width, wide), Ok(u64::MAX));
        *bytes.last_mut().unwrap() = 2;
        assert_eq!(integer(&mut &bytes[..], width, wide), Err(Error::IntegerOverflow));
    }
    for width in [0, 9] {
        assert_eq!(integer(&mut &[][..], width, bound), Err(Error::InvalidPrefix));
    }
}

#[test]
fn full_alphabet_and_padding() {
    let data: Vec<_> = (0..=255).collect();
    for input in std::iter::once(&data[..]).chain((0..8).map(|n| &b"0000000"[..n])) {
        let mut bytes = Vec::new();
        write_string(&mut bytes, input, true, limits()).unwrap();
        assert_eq!(string(&mut &bytes[..], limits(), &mut None).unwrap(), input);
    }
    assert_eq!(huffman::CODES[256], (0x3fffffff, 30));
    for (wire, error) in [("0081ff00", Error::LongPadding), ("00810000", Error::InvalidPadding),
        ("0084ffffffff00", Error::EndSymbol), ("000081ff", Error::LongPadding)] {
        assert_eq!(decoder(&funds()).decode(&hex(wire), 1), Err(error));
    }
}

#[test]
fn static_table_and_bad_references() {
    let a = funds();
    let mut d = decoder(&a);
    for (i, &pair) in STATIC.iter().enumerate() {
        let bytes = [129 + i as u8];
        assert_eq!(d.decode(&bytes, 1).unwrap()[0].pair(), pair);
    }
    assert!(d.table.entries.is_empty());
    for (wire, error) in [
        ("80", Error::ZeroIndex), ("be", Error::UnknownIndex), ("7e00", Error::UnknownIndex),
        ("ff80", Error::TruncatedInteger), ("00", Error::MissingString),
        ("000201", Error::TruncatedString), ("400000bf", Error::UnknownIndex),
        ("82be", Error::UnknownIndex), ("400001", Error::TruncatedString),
    ] {
        let mut bad = decoder(&a);
        assert_eq!(bad.decode(&hex(wire), 1), Err(error));
        assert_eq!(bad.decode(&[130], 1), Err(Error::Retired));
    }
}

#[test]
fn duplicates_directions_and_forwarding() {
    let a = funds();
    let mut d = decoder(&a);
    let wire = hex("4001ff01004001ff0100bf0f2f01611f2f0162");
    let fields = d.decode(&wire, 2).unwrap();
    assert_eq!(fields.len(), 5);
    assert_eq!(fields[0], fields[1]);
    assert_eq!(fields[2].pair(), (&[255][..], &[0][..]));
    assert_eq!(fields[3].form, Without);
    assert_eq!(fields[4].form, Never);
    assert_eq!(encoder(&a).encode(&fields[3..], false).unwrap(), hex("0001ff01611001ff0162"));
    assert_eq!(d.table.entries.len(), 2);
    assert_eq!(decoder(&a).decode(&[190], 1), Err(Error::UnknownIndex));
    assert_eq!(d.decode(&[190], 1).unwrap()[0].value, [0]);
}

#[test]
fn updates_eviction_and_acknowledgment() {
    let a = funds();
    let (mut d, mut e) = (decoder(&a), encoder(&a));
    assert_eq!(e.capacity(4097), Err(Error::UpdateAboveCeiling));
    for n in [60, 0, 12, 34] {
        e.capacity(n).unwrap();
    }
    let wire = e.encode(&[], false).unwrap();
    assert_eq!(wire, hex("203f03"));
    assert!(d.decode(wire, 1).unwrap().is_empty());
    for wire in ["4001780161", "7e0162"] {
        d.decode(&hex(wire), 1).unwrap();
        assert_eq!(d.table.size, 34);
    }
    assert_eq!(d.decode(&[190], 1).unwrap()[0], field("x", "b", Indexed));
    d.decode(&hex("7e026263"), 1).unwrap();
    assert_eq!(d.table.size, 0);
    d.decode(&hex("3fe11f400000"), 1).unwrap();
    d.acknowledged(0).unwrap();
    d.acknowledged(4096).unwrap();
    d.decode(&hex("203fe11f"), 1).unwrap();
    assert_eq!(d.decode(&[190], 1), Err(Error::UnknownIndex));
    for (wire, error) in [("8220", Error::LateUpdate), ("202020", Error::TooManyUpdates),
        ("2221", Error::ReversedUpdates), ("3fe21f", Error::UpdateAboveCeiling)] {
        assert_eq!(decoder(&a).decode(&hex(wire), 1), Err(error));
    }
    for (wire, error) in [("82", Error::MissingReduction), ("21", Error::InsufficientReduction)] {
        let mut d = decoder(&a);
        d.acknowledged(0).unwrap();
        d.acknowledged(34).unwrap();
        assert_eq!(d.decode(&hex(wire), 1), Err(error));
    }
}

#[test]
fn request_policy_and_discarded_streams() {
    let a = funds();
    let mut r = Requests::new(limits(), &a, &a).unwrap();
    let mut d = decoder(&a);
    assert_eq!(LOCAL_TABLE_SETTING, (1, 0));
    assert_eq!(r.encode(false, &[], false), Err(Error::NotAdmitted));
    let fields = [field(":method", "GET", Indexed), field("cookie", "x", Incremental),
        field("private", "abc", Without)];
    for n in [0, u32::MAX, 100, 0] {
        r.peer_setting(n);
        let bytes = r.encode(true, &fields, true).unwrap();
        if d.table.capacity != 0 {
            assert_eq!(bytes[0], 32);
        }
        assert!(d.decode(bytes, 1).unwrap().iter().all(|f| f.form == Never));
        assert_eq!(r.0.table.size, 0);
    }
    let mut incoming = decoder(&a);
    assert_eq!(incoming.table.capacity, 4096);
    incoming.decode(&hex("400000"), 1).unwrap();
    incoming.decode(&[190], 1).unwrap();
    incoming.acknowledged(0).unwrap();
    incoming.decode(&hex("20400000"), 1).unwrap();
    assert_eq!(incoming.table.size, 0);
}

fn raw(out: &mut Vec<u8>, len: usize) {
    write_integer(out, 0, 7, len as u64, limits().field_index).unwrap();
    out.resize(out.len() + len, 0);
}

#[test]
fn strings_and_refusal_drain() {
    let a = funds();
    for n in [16383, 16384, 16385, 65535, 65536, 65537] {
        let mut bytes = vec![0, 0];
        raw(&mut bytes, n);
        bytes.extend_from_slice(&[64, 1, b'x', 0]);
        let mut d = decoder(&a);
        let result = d.decode(&bytes, 1);
        if n > 65536 {
            assert_eq!(result, Err(Error::IntegerValue));
            continue;
        }
        if n > 16384 {
            assert_eq!(result, Err(Error::StringLimit));
            assert!(d.output.is_empty());
        } else {
            assert_eq!(result.unwrap()[0].value.len(), n);
        }
        assert_eq!(d.decode(&[190], 1).unwrap()[0].name, b"x");
    }
    let mut bytes = vec![64, 0];
    raw(&mut bytes, 16385);
    bytes.push(128);
    assert_eq!(decoder(&a).decode(&bytes, 1), Err(Error::ZeroIndex));
}

#[test]
fn section_count_block_and_frame_limits() {
    let a = funds();
    for n in [65535, 65536, 65537] {
        let mut bytes = Vec::new();
        for i in 0..4 {
            bytes.extend_from_slice(&[0, 0]);
            raw(&mut bytes, if i < 3 { 16352 } else { n - 49152 - 32 });
        }
        assert_eq!(decoder(&a).decode(&bytes, 1).err(), (n > SECTION).then_some(Error::SectionLimit));
    }
    for n in [1023, 1024, 1025] {
        assert_eq!(decoder(&a).decode(&vec![130; n], 1).err(),
            (n > FIELDS).then_some(Error::FieldLimit));
    }
    for n in [262143, 262144, 262145] {
        assert_eq!(decoder(&a).decode(&vec![130; n], 1).err(),
            Some(if n > BLOCK { Error::BlockLimit } else { Error::FieldLimit }));
    }
    for n in [255, 256, 257] {
        assert_eq!(decoder(&a).decode(&[], n).err(), (n > FRAMES).then_some(Error::FrameLimit));
    }
}

#[test]
fn leases_and_atomic_encoding() {
    let a = funds();
    let none = Account::new(0);
    let left = || a.0.load(Ordering::Relaxed);
    let start = left();
    assert!(matches!(Decoder::new(limits(), &a, &none), Err(Error::AggregateLimit)));
    assert!(matches!(Decoder::new(limits(), &none, &a), Err(Error::ConnectionLimit)));
    assert_eq!(left(), start);
    let mut e = encoder(&a);
    assert!(left() < start);
    let fields = [field("x", "y", Incremental), field("z", "v", Indexed)];
    assert_eq!(e.encode(&fields, false), Err(Error::UnknownIndex));
    assert_eq!(e.table.size, 0);
    assert_eq!(e.encode(&[field("x", &"a".repeat(16385), Never)], false), Err(Error::StringLimit));
    drop(e);
    assert_eq!(left(), start);
    let mut l = limits();
    l.section = 41;
    assert_eq!(Decoder::new(l, &a, &a).unwrap().decode(&[130], 1), Err(Error::SectionLimit));
}

#[test]
fn configured_per_use_bounds() {
    for (width, tag, form) in [(7, 128, 0), (6, 64, 1), (4, 16, 1), (5, 32, 2), (7, 0, 3)] {
        for n in [254, 255, 256] {
            let mut l = limits();
            let selected = match form {
                0 => &mut l.field_index,
                1 => &mut l.name_index,
                2 => &mut l.table_update,
                _ => &mut l.encoded_length,
            };
            *selected = Bound { value: 255, octets: 8 };
            let mut bytes = if form == 3 { vec![0, 0] } else { Vec::new() };
            write_integer(&mut bytes, tag, width, n, limits().field_index).unwrap();
            let a = funds();
            let mut d = Decoder::new(l, &a, &a).unwrap();
            let err = d.decode(&bytes, 1).err();
            assert_eq!(err, if n > 255 {
                Some(Error::IntegerValue)
            } else {
                match form {
                    0 | 1 => Some(Error::UnknownIndex),
                    2 => None,
                    _ => Some(Error::TruncatedString),
                }
            });
        }
    }
    let mut l = limits();
    l.name_index.octets = 1;
    let a = funds();
    assert_eq!(Decoder::new(l, &a, &a).unwrap().decode(&[15, 0, 0], 1), Err(Error::IntegerOctets));
    assert_eq!(encoder(&a).encode(&[field("cookie", "", Never)], false).unwrap(), [31, 17, 0]);
}

#[test]
fn zero_capacity_and_short_limits() {
    let a = funds();
    let mut l = limits();
    l.table = 0;
    l.block = 3;
    let mut e = Encoder::new(l, &a, &a).unwrap();
    assert_eq!(e.encode(&[field("x", "y", Incremental)], false), Err(Error::BlockLimit));
    let mut d = Decoder::new(l, &a, &a).unwrap();
    assert_eq!(d.acknowledged(1), Err(Error::UpdateAboveCeiling));
    assert_eq!(d.decode(&[64, 0, 0], 1).unwrap().len(), 1);
    assert_eq!(d.table.size, 0);
    assert_eq!(d.decode(&[190], 1), Err(Error::UnknownIndex));
}
