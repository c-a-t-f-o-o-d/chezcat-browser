//! TLS records as a robustness target: the first flights of a server, built
//! here and then changed, read by the TLS client from memory.

use super::*;
use crate::tls::TlsStream;
use crate::x509::parse_pem_certificates;
use std::collections::BTreeSet;
use std::io::{Cursor, Read, Write};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// A peer in memory: it sends what it was given and takes whatever the client writes.
struct Wire(Cursor<Vec<u8>>);

impl Read for Wire {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buffer)
    }
}

impl Write for Wire {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The random value by which a server asks for a second hello.
const RETRY: [u8; 32] = [
    0xcf, 0x21, 0xad, 0x74, 0xe5, 0x9a, 0x61, 0x11, 0xbe, 0x1d, 0x8c, 0x02, 0x1e, 0x65, 0xb8, 0x91, 0xc2, 0xa2, 0x11, 0x16, 0x7a,
    0xbb, 0x8c, 0x5e, 0x07, 0x9e, 0x09, 0xe2, 0xc8, 0xa8, 0x33, 0x9c,
];

/// The base point of each curve, as a server's key share.
const X25519_SHARE: [u8; 32] = [9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const P256_SHARE: [u8; 65] = [
    0x04, 0x6b, 0x17, 0xd1, 0xf2, 0xe1, 0x2c, 0x42, 0x47, 0xf8, 0xbc, 0xe6, 0xe5, 0x63, 0xa4, 0x40, 0xf2, 0x77, 0x03, 0x7d, 0x81,
    0x2d, 0xeb, 0x33, 0xa0, 0xf4, 0xa1, 0x39, 0x45, 0xd8, 0x98, 0xc2, 0x96, 0x4f, 0xe3, 0x42, 0xe2, 0xfe, 0x1a, 0x7f, 0x9b, 0x8e,
    0xe7, 0xeb, 0x4a, 0x7c, 0x0f, 0x9e, 0x16, 0x2b, 0xce, 0x33, 0x57, 0x6b, 0x31, 0x5e, 0xce, 0xcb, 0xb6, 0x40, 0x68, 0x37, 0xbf,
    0x51, 0xf5,
];

fn record(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut record = vec![kind, 3, 3];
    record.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    record.extend_from_slice(payload);
    record
}

fn message(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut message = vec![kind];
    message.extend_from_slice(&(body.len() as u32).to_be_bytes()[1..]);
    message.extend_from_slice(body);
    message
}

fn extension(kind: u16, body: &[u8]) -> Vec<u8> {
    let mut extension = kind.to_be_bytes().to_vec();
    extension.extend_from_slice(&(body.len() as u16).to_be_bytes());
    extension.extend_from_slice(body);
    extension
}

fn server_hello(random: &[u8; 32], suite: u16, extensions: &[Vec<u8>]) -> Vec<u8> {
    let extensions = extensions.concat();
    let mut body = vec![3, 3];
    body.extend_from_slice(random);
    // The client sends no session, so none comes back; then the suite and no compression.
    body.push(0);
    body.extend_from_slice(&suite.to_be_bytes());
    body.push(0);
    body.extend_from_slice(&(extensions.len() as u16).to_be_bytes());
    body.extend_from_slice(&extensions);
    message(2, &body)
}

/// What stands for the encrypted rest of a flight. The target has no keys, so the client refuses it.
fn sealed() -> Vec<u8> {
    record(23, &[0x5a; 80])
}

/// A TLS 1.3 server hello with a share on the client's curve, and the records after it.
fn modern(suite: u16) -> Vec<u8> {
    let share = [&[0, 0x1d, 0, 32][..], &X25519_SHARE].concat();
    let hello = server_hello(&[0x52; 32], suite, &[extension(43, &[3, 4]), extension(51, &share)]);
    [record(22, &hello), record(20, &[1]), sealed()].concat()
}

/// A request for a second hello on the other curve, and the hello that answers it.
fn retried() -> Vec<u8> {
    let retry = server_hello(&RETRY, 0x1301, &[extension(43, &[3, 4]), extension(51, &[0, 0x17])]);
    let share = [&[0, 0x17, 0, 65][..], &P256_SHARE].concat();
    let hello = server_hello(&[0x52; 32], 0x1301, &[extension(43, &[3, 4]), extension(51, &share)]);
    [record(22, &retry), record(20, &[1]), record(22, &hello), sealed()].concat()
}

/// A TLS 1.2 flight in the clear: hello, certificate chain, key exchange with
/// a signature that is only shaped like one, and the end of the hello.
fn older(random: &[u8; 32], suite: u16, chain: &[u8], scheme: u16, signature: &[u8]) -> Vec<u8> {
    let hello = server_hello(
        random,
        suite,
        &[extension(0xff01, &[0]), extension(23, &[]), extension(11, &[1, 0]), extension(16, b"\x00\x09\x08http/1.1")],
    );
    let mut list = Vec::new();
    for certificate in parse_pem_certificates(chain).expect("a chain of the project") {
        list.extend_from_slice(&(certificate.len() as u32).to_be_bytes()[1..]);
        list.extend_from_slice(&certificate);
    }
    let certificates = message(11, &[&(list.len() as u32).to_be_bytes()[1..], &list[..]].concat());
    let mut exchange = vec![3, 0, 0x1d, 32];
    exchange.extend_from_slice(&X25519_SHARE);
    exchange.extend_from_slice(&scheme.to_be_bytes());
    exchange.extend_from_slice(&(signature.len() as u16).to_be_bytes());
    exchange.extend_from_slice(signature);
    [record(22, &hello), record(22, &[certificates, message(12, &exchange), message(14, &[])].concat())].concat()
}

/// Server flights that the client reads up to the first thing only a real server could send.
fn seeds() -> &'static [&'static [u8]] {
    static SEEDS: OnceLock<Vec<&'static [u8]>> = OnceLock::new();
    SEEDS.get_or_init(|| {
        let curve = [&[0x30, 0x44, 0x02, 0x20][..], &[0x11; 32], &[0x02, 0x20], &[0x22; 32]].concat();
        let rsa = [0x33; 256];
        let p256 = include_bytes!("../tools/https-demo/server-p256-chain.pem");
        let p384 = include_bytes!("../tools/https-demo/server-p384-chain.pem");
        let rsa_chain = include_bytes!("../tools/https-demo/server-chain.pem");
        // A TLS 1.3 server that answers with TLS 1.2 must mark its random value so.
        let mut marked = [0x52; 32];
        marked[24..].copy_from_slice(b"DOWNGRD\x01");
        let flights = vec![
            modern(0x1301),
            modern(0x1302),
            modern(0x1303),
            retried(),
            older(&[0x52; 32], 0xc02b, p256, 0x0403, &curve),
            older(&[0x52; 32], 0xc02c, p384, 0x0503, &curve),
            older(&[0x52; 32], 0xc02f, rsa_chain, 0x0804, &rsa),
            older(&[0x52; 32], 0xc027, rsa_chain, 0x0401, &rsa),
            older(&marked, 0xc02b, p256, 0x0403, &curve),
            // A fatal alert: no suite in common.
            record(21, &[2, 40]),
        ];
        flights.into_iter().map(|flight| &*Box::leak(flight.into_boxed_slice())).collect()
    })
}

static TOKENS: &[&[u8]] = &[
    // Record headers and lengths at the limits.
    &[22, 3, 3],
    &[23, 3, 3],
    &[21, 3, 3],
    &[24, 3, 3],
    &[22, 3, 1],
    &[20, 3, 3, 0, 1, 1],
    &[21, 3, 3, 0, 2, 1, 0],
    &[21, 3, 3, 0, 2, 2, 10],
    &[0, 0],
    &[0x40, 0x00],
    &[0x40, 0x01],
    &[0x41, 0x00],
    &[0xff, 0xff],
    // Handshake messages.
    &[2],
    &[4],
    &[8],
    &[11],
    &[12],
    &[13],
    &[14],
    &[15],
    &[20],
    &[24],
    &[0, 0, 0],
    &[0xff, 0xff, 0xff],
    // Versions, suites, curves and signature schemes.
    &[3, 4],
    &[3, 3],
    &[3, 2],
    &[3, 0],
    &[0x13, 1],
    &[0x13, 2],
    &[0x13, 3],
    &[0xc0, 0x2b],
    &[0xc0, 0x2f],
    &[0xc0, 0x27],
    &[0, 0x9c],
    &[0, 0xff],
    &[0, 0x1d],
    &[0, 0x17],
    &[0, 0x18],
    &[1, 0],
    &[4, 3],
    &[8, 4],
    &[4, 1],
    &[2, 1],
    // Extensions.
    &[0, 43, 0, 2, 3, 4],
    &[0, 43, 0, 2, 3, 3],
    &[0, 51],
    &[0, 41],
    &[0, 44],
    &[0, 5],
    &[0, 16],
    &[0, 23, 0, 0],
    &[0xff, 1, 0, 1, 0],
    &RETRY,
    b"DOWNGRD\x01",
    b"DOWNGRD\x00",
];

fn roots() -> &'static [Vec<u8>] {
    static ROOTS: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    ROOTS.get_or_init(|| parse_pem_certificates(include_bytes!("../tools/https-demo/demo-roots.pem")).expect("the demo roots"))
}

/// A day on which the project's test certificates are valid.
fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_794_182_400)
}

/// Why the client ends the handshake with this flight. The client's own
/// random values are fixed, so the same flight always gives the same answer.
fn refusal(flight: &[u8]) -> Option<String> {
    let mut wire = Wire(Cursor::new(flight.to_vec()));
    TlsStream::connect(&mut wire, "localhost", roots(), now(), [0x31; 64], || Ok(())).err()
}

fn read(input: &[u8]) {
    let _ = refusal(input);
}

fn target() -> Target {
    Target {
        name: "tls",
        seeds: seeds(),
        tokens: TOKENS,
        longest: 8 * 1024,
        // A chain with RSA signatures in a test build on a busy machine.
        time: Duration::from_secs(30),
        hang: Duration::from_secs(300),
        memory: 64 << 20,
        parse: read,
    }
}

/// A refusal without its numbers, so that the same kind of refusal counts once.
fn kind(refusal: &str) -> String {
    refusal.lines().next().unwrap_or("").chars().filter(|letter| !letter.is_ascii_digit()).collect()
}

#[test]
fn every_tls_seed_is_well_formed() {
    let refusals: Vec<String> = seeds().iter().map(|seed| refusal(seed).expect("no seed has a server's keys")).collect();
    // TLS 1.3: the hello is accepted and keys are made; the record after it does not open.
    for refusal in &refusals[..4] {
        assert!(refusal.contains("authentication failed"), "{refusal}");
    }
    // TLS 1.2: the hello and the certificate chain are accepted; the signature over the key exchange is not.
    for refusal in &refusals[4..8] {
        assert!(refusal.contains("ServerKeyExchange verification failed"), "{refusal}");
    }
    assert!(refusals[8].contains("downgrade sentinel"), "{}", refusals[8]);
    assert!(refusals[9].contains("handshake_failure"), "{}", refusals[9]);
}

#[test]
fn changed_flights_do_not_break_the_tls_client() {
    let target = target();
    let count = inputs(1000);
    let report = run(&target, seed(0x7153), count);
    println!("{}", report.describe());
    assert!(report.failures.is_empty(), "{}", report.describe());
    assert_eq!(report.inputs, count);
}

#[test]
fn the_tls_target_reaches_many_refusals() {
    let target = target();
    let known: BTreeSet<String> = seeds().iter().filter_map(|seed| refusal(seed)).map(|refusal| kind(&refusal)).collect();
    let mut reached = BTreeSet::new();
    for number in 0..1000 {
        if let Some(refusal) = refusal(&nth_input(&target, 0x7153, number)) {
            reached.insert(kind(&refusal));
        }
    }
    let new = reached.difference(&known).count();
    println!("REACHED {} kinds of refusal, {new} of them not from a seed", reached.len());
    assert!(new >= 20, "{reached:#?}");
}
