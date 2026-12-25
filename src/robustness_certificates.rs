//! Certificates as a robustness target: the text blocks of a bundle, and the
//! encoded bytes in the place of a server's certificate, of its issuer and
//! of a trusted root.

use super::*;
use crate::x509::{parse_pem_certificates, verify_server};
use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// The project's own test chains and roots, as the text files they are kept in.
static BUNDLES: &[&[u8]] = &[
    include_bytes!("../tools/https-demo/server-chain.pem"),
    include_bytes!("../tools/https-demo/server-p256-chain.pem"),
    include_bytes!("../tools/https-demo/server-p384-chain.pem"),
    include_bytes!("../tools/https-demo/demo-roots.pem"),
    include_bytes!("../tools/fixtures/media-tls-wrong-san/wrong-san-chain.pem"),
    include_bytes!("../tools/fixtures/media-tls-wrong-san/root.pem"),
];

struct Known {
    /// The first bundle: a server's certificate and its issuers.
    chain: Vec<Vec<u8>>,
    /// The roots that this chain leads to.
    roots: Vec<Vec<u8>>,
    /// Every bundle as text, and every certificate of every bundle as encoded bytes.
    seeds: Vec<&'static [u8]>,
}

fn known() -> &'static Known {
    static KNOWN: OnceLock<Known> = OnceLock::new();
    KNOWN.get_or_init(|| {
        let read = |bundle: &[u8]| parse_pem_certificates(bundle).expect("every bundle is well formed");
        let mut seeds: Vec<&'static [u8]> = BUNDLES.to_vec();
        let mut seen = BTreeSet::new();
        for bundle in BUNDLES {
            for certificate in read(bundle) {
                if seen.insert(certificate.clone()) {
                    // The driver keeps its seeds for the whole run.
                    seeds.push(Box::leak(certificate.into_boxed_slice()));
                }
            }
        }
        Known { chain: read(BUNDLES[0]), roots: read(BUNDLES[3]), seeds }
    })
}

/// A moment at which the test chains are valid.
fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_794_182_400)
}

static TOKENS: &[&[u8]] = &[
    b"-----BEGIN CERTIFICATE-----\n",
    b"-----END CERTIFICATE-----\n",
    b"-----BEGIN PRIVATE KEY-----\n",
    b"=",
    b"==",
    b"\r\n",
    // Lengths: none, the indefinite form, and long forms that claim too much.
    b"\x00",
    b"\x80",
    b"\x81\xff",
    b"\x82\xff\xff",
    b"\x84\xff\xff\xff\xff",
    // A sequence, a set, the version and extension wrappers, each with no content.
    b"\x30\x00",
    b"\x31\x00",
    b"\xa0\x00",
    b"\xa3\x00",
    // Integers: zero, negative, and one with a needless leading byte.
    b"\x02\x01\x00",
    b"\x02\x01\xff",
    b"\x02\x02\x00\x01",
    // Truth values, an empty bit string and one with unused bits, no value.
    b"\x01\x01\xff",
    b"\x01\x01\x01",
    b"\x03\x01\x00",
    b"\x03\x02\x07\x80",
    b"\x05\x00",
    // Times in both forms, at the edges of what a certificate may say.
    b"\x17\x0d500101000000Z",
    b"\x17\x0d491231235959Z",
    b"\x18\x0f99991231235959Z",
    b"\x18\x0f20260230000000Z",
    // Signature and key kinds.
    b"\x06\x09\x2a\x86\x48\x86\xf7\x0d\x01\x01\x0b",
    b"\x06\x09\x2a\x86\x48\x86\xf7\x0d\x01\x01\x0a",
    b"\x06\x09\x2a\x86\x48\x86\xf7\x0d\x01\x01\x05",
    b"\x06\x08\x2a\x86\x48\xce\x3d\x04\x03\x02",
    b"\x06\x07\x2a\x86\x48\xce\x3d\x02\x01",
    b"\x06\x03\x2b\x65\x70",
    // Extensions: names, constraints, key use, purposes, name limits, policies.
    b"\x06\x03\x55\x1d\x11",
    b"\x06\x03\x55\x1d\x13",
    b"\x06\x03\x55\x1d\x0f",
    b"\x06\x03\x55\x1d\x25",
    b"\x06\x03\x55\x1d\x1e",
    b"\x06\x03\x55\x1d\x20",
    // Names in an alternative-name list: a host, an address, a wildcard.
    b"\x82\x09localhost",
    b"\x82\x0b*.localhost",
    b"\x87\x04\x7f\x00\x00\x01",
    b"\x82\x00",
];

/// Every way the target reads the input, with the refusal of each reading
/// that was refused.
fn readings(input: &[u8]) -> Vec<String> {
    let known = known();
    let verify = |chain: &[Vec<u8>], roots: &[Vec<u8>]| verify_server(chain, roots, "localhost", now()).err();
    let mut refusals = Vec::new();
    // Text blocks, as a server's chain or a file of roots is read.
    match parse_pem_certificates(input) {
        Ok(certificates) => {
            refusals.extend(verify(&certificates, &known.roots));
            refusals.extend(verify(&known.chain, &certificates));
        }
        Err(refusal) => refusals.push(refusal),
    }
    // Encoded bytes as the server's own certificate, alone and before the issuers of a test chain.
    let changed = input.to_vec();
    refusals.extend(verify(std::slice::from_ref(&changed), &known.roots));
    let mut chain = known.chain.clone();
    chain[0] = changed.clone();
    refusals.extend(verify(&chain, &known.roots));
    // As the issuer of a test certificate, and as the only trusted root.
    refusals.extend(verify(&[known.chain[0].clone(), changed.clone()], &known.roots));
    refusals.extend(verify(&known.chain, std::slice::from_ref(&changed)));
    refusals
}

fn verify(input: &[u8]) {
    let _ = readings(input);
}

fn target(name: &'static str, parse: fn(&[u8])) -> Target {
    Target {
        name,
        seeds: &known().seeds,
        tokens: TOKENS,
        longest: 8 * 1024,
        // A test build on a busy machine, with several signature checks for one input.
        time: Duration::from_secs(20),
        hang: Duration::from_secs(300),
        memory: 32 << 20,
        parse,
    }
}

/// The different refusals that a run has met. Numbers are left out, so that
/// one check with many values counts once.
static REFUSALS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn verify_and_note_refusals(input: &[u8]) {
    let refusals = readings(input);
    let mut noted = REFUSALS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    noted.extend(refusals.into_iter().map(|refusal| refusal.chars().filter(|character| !character.is_ascii_digit()).collect::<String>()));
}

#[test]
fn every_certificate_seed_is_well_formed() {
    let known = known();
    assert!(known.chain.len() >= 2 && !known.roots.is_empty());
    assert!(known.seeds.len() > BUNDLES.len() + 4);
    assert!(verify_server(&known.chain, &known.roots, "localhost", now()).is_ok());
    assert!(verify_server(&known.chain, &known.roots, "wrong.invalid", now()).is_err());
    for seed in &known.seeds {
        verify(seed);
    }
}

#[test]
fn changed_certificates_do_not_break_the_verifier() {
    let target = target("certificates", verify);
    let count = inputs(2_000);
    let report = run(&target, seed(0xce27), count);
    println!("{}", report.describe());
    assert!(report.failures.is_empty(), "{}", report.describe());
    assert_eq!(report.inputs, count);
}

#[test]
fn the_certificate_target_meets_many_different_refusals() {
    // The changes are not all refused by the first check of the encoding:
    // they reach the checks of names, times, constraints and signatures.
    let target = target("certificates noted", verify_and_note_refusals);
    let report = run(&target, 0xce27, 2_000);
    assert!(report.failures.is_empty(), "{}", report.describe());
    let noted = REFUSALS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    println!("certificates: {} different refusals", noted.len());
    assert!(noted.len() >= 24, "{noted:#?}");
}
