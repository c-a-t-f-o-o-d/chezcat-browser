use super::*;
struct TestHash;
impl Hashes for TestHash {
    fn hash(&self, a: Algorithm, v: &[u8]) -> Result<Vec<u8>> {
        Ok(match a {
            Algorithm::Md5 => legacy::md5(v).to_vec(),
            Algorithm::Sha256 => sha(v, false),
            Algorithm::Sha512_256 => sha(v, true),
        })
    }
}
// FIPS 180-4, test-only one-shot compression with 32 or 64 bit words.
fn sha(input: &[u8], wide: bool) -> Vec<u8> {
    sha_variant(input, wide, false)
}
fn sha_variant(input: &[u8], wide: bool, example: bool) -> Vec<u8> {
    const K: [u64; 80] = [
        0x428a2f98d728ae22,
        0x7137449123ef65cd,
        0xb5c0fbcfec4d3b2f,
        0xe9b5dba58189dbbc,
        0x3956c25bf348b538,
        0x59f111f1b605d019,
        0x923f82a4af194f9b,
        0xab1c5ed5da6d8118,
        0xd807aa98a3030242,
        0x12835b0145706fbe,
        0x243185be4ee4b28c,
        0x550c7dc3d5ffb4e2,
        0x72be5d74f27b896f,
        0x80deb1fe3b1696b1,
        0x9bdc06a725c71235,
        0xc19bf174cf692694,
        0xe49b69c19ef14ad2,
        0xefbe4786384f25e3,
        0xfc19dc68b8cd5b5,
        0x240ca1cc77ac9c65,
        0x2de92c6f592b0275,
        0x4a7484aa6ea6e483,
        0x5cb0a9dcbd41fbd4,
        0x76f988da831153b5,
        0x983e5152ee66dfab,
        0xa831c66d2db43210,
        0xb00327c898fb213f,
        0xbf597fc7beef0ee4,
        0xc6e00bf33da88fc2,
        0xd5a79147930aa725,
        0x6ca6351e003826f,
        0x142929670a0e6e70,
        0x27b70a8546d22ffc,
        0x2e1b21385c26c926,
        0x4d2c6dfc5ac42aed,
        0x53380d139d95b3df,
        0x650a73548baf63de,
        0x766a0abb3c77b2a8,
        0x81c2c92e47edaee6,
        0x92722c851482353b,
        0xa2bfe8a14cf10364,
        0xa81a664bbc423001,
        0xc24b8b70d0f89791,
        0xc76c51a30654be30,
        0xd192e819d6ef5218,
        0xd69906245565a910,
        0xf40e35855771202a,
        0x106aa07032bbd1b8,
        0x19a4c116b8d2d0c8,
        0x1e376c085141ab53,
        0x2748774cdf8eeb99,
        0x34b0bcb5e19b48a8,
        0x391c0cb3c5c95a63,
        0x4ed8aa4ae3418acb,
        0x5b9cca4f7763e373,
        0x682e6ff3d6b2b8a3,
        0x748f82ee5defb2fc,
        0x78a5636f43172f60,
        0x84c87814a1f0ab72,
        0x8cc702081a6439ec,
        0x90befffa23631e28,
        0xa4506cebde82bde9,
        0xbef9a3f7b2c67915,
        0xc67178f2e372532b,
        0xca273eceea26619c,
        0xd186b8c721c0c207,
        0xeada7dd6cde0eb1e,
        0xf57d4f7fee6ed178,
        0x6f067aa72176fba,
        0xa637dc5a2c898a6,
        0x113f9804bef90dae,
        0x1b710b35131c471b,
        0x28db77f523047d84,
        0x32caab7b40c72493,
        0x3c9ebe0a15c9bebc,
        0x431d67c49c100d4c,
        0x4cc5d4becb3e42b6,
        0x597f299cfc657e2a,
        0x5fcb6fab3ad6faec,
        0x6c44198c4a475817,
    ];
    let mut state: [u64; 8] = if example {
        [
            0x6a09e667f3bcc908,
            0xbb67ae8584caa73b,
            0x3c6ef372fe94f82b,
            0xa54ff53a5f1d36f1,
            0x510e527fade682d1,
            0x9b05688c2b3e6c1f,
            0x1f83d9abfb41bd6b,
            0x5be0cd19137e2179,
        ]
    } else if wide {
        [
            0x22312194fc2bf72c,
            0x9f555fa3c84c64c2,
            0x2393b86b6f53b151,
            0x963877195940eabd,
            0x96283ee2a88effe3,
            0xbe5e1e2553863992,
            0x2b0199fc2c85b8aa,
            0x0eb72ddc81c52ca2,
        ]
    } else {
        [
            0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
            0x5be0cd19,
        ]
    };
    let bytes = if wide { 8 } else { 4 };
    let mut padded = input.to_vec();
    padded.push(128);
    while (padded.len() + 2 * bytes) % (16 * bytes) != 0 {
        padded.push(0)
    }
    if wide {
        padded.extend_from_slice(&[0; 8])
    }
    padded.extend_from_slice(&(input.len() as u64 * 8).to_be_bytes());
    let rot = |v: u64, n: u32| {
        if wide {
            v.rotate_right(n)
        } else {
            (v as u32).rotate_right(n) as u64
        }
    };
    let add = |nums: &[u64]| {
        nums.iter().fold(0u64, |a, &v| a.wrapping_add(v))
            & if wide { u64::MAX } else { u32::MAX as u64 }
    };
    let sigma = |v: u64, u: [u32; 3], s: [u32; 3], shift: bool| {
        let [a, b, c] = if wide { u } else { s };
        rot(v, a) ^ rot(v, b) ^ if shift { v >> c } else { rot(v, c) }
    };
    for block in padded.chunks_exact(16 * bytes) {
        let mut w = [0u64; 80];
        for (slot, p) in w.iter_mut().zip(block.chunks_exact(bytes)) {
            *slot = p.iter().fold(0, |n, &c| n << 8 | u64::from(c))
        }
        let mut x = state;
        for i in 0..if wide { 80 } else { 64 } {
            if i >= 16 {
                w[i] = add(&[
                    w[i - 16],
                    w[i - 7],
                    sigma(w[i - 15], [1, 8, 7], [7, 18, 3], true),
                    sigma(w[i - 2], [19, 61, 6], [17, 19, 10], true),
                ])
            }
            let [a, b, c, d, e, f, g, h] = x;
            let t = add(&[
                h,
                sigma(e, [14, 18, 41], [6, 11, 25], false),
                (e & f) ^ (!e & g),
                K[i] >> (64 - 8 * bytes),
                w[i],
            ]);
            let u = add(&[
                sigma(a, [28, 34, 39], [2, 13, 22], false),
                (a & b) ^ (a & c) ^ (b & c),
            ]);
            x = [add(&[t, u]), a, b, c, add(&[t, d]), e, f, g]
        }
        for (v, n) in state.iter_mut().zip(x) {
            *v = add(&[*v, n])
        }
    }
    let mut out = Vec::new();
    for v in state {
        out.extend_from_slice(&v.to_be_bytes()[8 - bytes..])
    }
    out.truncate(32);
    out
}
fn b() -> Budget<'static> {
    Budget {
        remaining: 20000,
        stop: &|| false,
    }
}
fn challenge(s: &str) -> Challenge {
    parse(&[s], &mut b()).unwrap().remove(0)
}
fn login() -> Login<'static> {
    Login {
        username: "Mufasa",
        password: "Circle of Life",
    }
}
fn request() -> Request<'static> {
    Request {
        method: "GET",
        uri: "/dir/index.html",
        entity: None,
        cnonce: "f2/wE4q74E6zIJEtWaHKaf5wv/H5QzzpXusqGemxURZJ",
        userhash: false,
    }
}
#[test]
fn basic_rfc7617() {
    let c = challenge("Basic realm=foo, charset=\"UTF-8\"");
    for (username, password, want) in [
        (
            "Aladdin",
            "open sesame",
            "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==",
        ),
        ("test", "123£", "Basic dGVzdDoxMjPCow=="),
    ] {
        let value = basic(&c, Login { username, password }, &mut b()).unwrap();
        assert_eq!(value, want);
        assert_eq!(
            credentials(&value, &mut b()).unwrap().token68.as_deref(),
            Some(&value[6..])
        )
    }
    assert_eq!(
        basic(
            &c,
            Login {
                username: "bad:",
                password: ""
            },
            &mut b()
        ),
        Err(Error::Invalid)
    );
    assert_eq!(
        Side::challenge(407).unwrap().names()[1],
        "Proxy-Authorization"
    );
}
#[test]
fn rfc7616_digest() {
    for (a, expected) in [
        ("MD5", "8ca523f5e9506fed4657c9700eebdbec"),
        (
            "SHA-256",
            "753927fa0e85d155564e2e272a28d1802ca10daf4496794697cf8db5856cb6c1",
        ),
    ] {
        let c = challenge(&format!(
            r#"Digest realm="http-auth@example.org",qop="auth, auth-int",algorithm={a},nonce="7ypf/xlj9XXwfDPEoM4URrv/xwf94BcCAzFZH4GiTo0v""#
        ));
        let (s, _) = digest(
            &c,
            login(),
            request(),
            &mut Nonce::default(),
            &TestHash,
            &mut b(),
        )
        .unwrap();
        assert_eq!(
            credentials(&s, &mut b()).unwrap().get("response"),
            Some(expected)
        )
    }
}
#[test]
fn international_digest() {
    assert_eq!(
        hex(&sha(b"abc", true)),
        "53048e2681941ef99b2e29b76b4c7dabe4c2d0c634fc6d46e0e2f13107e7af23"
    );
    let c = challenge(
        r#"Digest realm="api@example.org",qop="auth",algorithm=SHA-512-256,nonce="5TsQWLVdgBdmrQ0XsxbDODV+57QdFR34I9HAbC/RVvkK",charset=UTF-8,userhash=true"#,
    );
    // Section 3.9.2 uses the first 256 bits of SHA-512. Keep its
    // arithmetic separate from the SHA-512/256 algorithm in FIPS 180-4.
    struct PrintedExample;
    impl Hashes for PrintedExample {
        fn hash(&self, a: Algorithm, data: &[u8]) -> Result<Vec<u8>> {
            assert_eq!(a, Algorithm::Sha512_256);
            Ok(sha_variant(data, true, true))
        }
    }
    for example in [true, false] {
        let provider: &dyn Hashes = if example { &PrintedExample } else { &TestHash };
        for userhash in [true, false] {
            let req = Request {
                cnonce: "NTg6RKcb9boFIAS3KrFK9BGeh+iDa/sm6jUMp2wds69v",
                uri: "/doe.json",
                userhash,
                ..request()
            };
            let (s, _) = digest(
                &c,
                Login {
                    username: "Jäsøn Doe",
                    password: "Secret, or not?",
                },
                req,
                &mut Nonce::default(),
                provider,
                &mut b(),
            )
            .unwrap();
            let parsed = credentials(&s, &mut b()).unwrap();
            if userhash {
                assert_eq!(
                    parsed.get("username"),
                    Some(if example {
                        "488869477bf257147b804c45308cd62ac4e25eb717b12b298c79e62dcea254ec"
                    } else {
                        "793263caabb707a56211940d90411ea4a575adeccb7e360aeb624ed06ece9b0b"
                    })
                )
            } else {
                assert_eq!(
                    parsed.get("username*"),
                    Some("UTF-8''J%C3%A4s%C3%B8n%20Doe")
                )
            }
            assert_eq!(
                parsed.get("response"),
                Some(if example {
                    "ae66e67d6b427bd3f120414a82e4acff38e8ecd9101d6c861229025f607a79dd"
                } else {
                    "3798d4131c277846293534c3edc11bd8a5e4cdcbff78b05db9d95eeb1cec68a5"
                })
            )
        }
    }
}
#[test]
fn sessions_entity_and_server_proof() {
    for alg in ["MD5-sess", "SHA-256-sess", "SHA-512-256-sess"] {
        let mut n = Nonce::default();
        let c = challenge(&format!(
            "Digest algorithm={alg},realm=test,nonce=first,qop=auth-int"
        ));
        let (_, proof) = digest(
            &c,
            login(),
            Request {
                entity: Some(b"request"),
                ..request()
            },
            &mut n,
            &TestHash,
            &mut b(),
        )
        .unwrap();
        assert_eq!(n.next(&c), Ok(2));
        assert!(n
            .stale(&challenge("Digest stale=true,nonce=second"))
            .unwrap());
        let rsp = proof
            .response(&TestHash, "", Some(b"reply"), &mut b())
            .unwrap();
        let info = format!(
            "rspauth=\"{rsp}\", qop=auth-int,nc=00000001,cnonce=\"{}\",nextnonce=second",
            proof.cnonce
        );
        assert_eq!(
            proof.verify(&[&info], Some(b"reply"), &TestHash, &mut b()),
            Ok(Some("second".into()))
        );
        assert_eq!(
            proof.verify(&[&info], Some(b"bad"), &TestHash, &mut b()),
            Err(Error::Proof)
        );
        n.count = u32::MAX;
        assert_eq!(n.next(&c), Err(Error::Count));
    }
}
#[test]
fn fields_selection_and_failures() {
    let list = parse(
        &[
            r#"Basic realm="a, b", Bearer ab_==, Digest realm="r",nonce=n"#,
            "Digest algorithm=SHA-256,realm=r,nonce=abc",
        ],
        &mut b(),
    )
    .unwrap();
    assert_eq!(list.len(), 4);
    assert_eq!(
        strongest(&list, false, |_| true, &mut b())
            .unwrap()
            .get("algorithm"),
        Some("SHA-256")
    );
    for v in ["Basic realm=\"a", "B abc=()", "=x", "Foo\r", ""] {
        assert_eq!(parse(&[v], &mut b()), Err(Error::Syntax))
    }
    assert_eq!(
        parse(&["Digest Realm=a,realm=b"], &mut b()),
        Err(Error::Duplicate)
    );
    assert_eq!(
        parse(
            &["Basic"],
            &mut Budget {
                remaining: 0,
                ..b()
            }
        ),
        Err(Error::Limit)
    );
    assert_eq!(
        parse(
            &[],
            &mut Budget {
                stop: &|| true,
                ..b()
            }
        ),
        Err(Error::Cancelled)
    );
    assert_eq!(
        strongest(&[], true, |_| true, &mut b()),
        Err(Error::Unsupported)
    );
    let space = Space {
        side: Side::Origin,
        scheme: "basic".into(),
        authority: "https://example.com".into(),
        realm: "area".into(),
    };
    assert!(space
        .covers(&space, "/a/x", "/a/b", "", &[], &mut b())
        .unwrap());
    assert!(!space
        .covers(&space, "/a/x", "/ab", "", &[], &mut b())
        .unwrap());
}
#[test]
fn wrong_hash_length_and_stale_nonce() {
    struct Short;
    impl Hashes for Short {
        fn hash(&self, _: Algorithm, _: &[u8]) -> Result<Vec<u8>> {
            Ok(vec![0])
        }
    }
    let c = challenge("Digest realm=private,nonce=n,algorithm=SHA-256,qop=auth");
    let mut n = Nonce::default();
    assert!(matches!(
        digest(&c, login(), request(), &mut n, &Short, &mut b()),
        Err(Error::Hash)
    ));
    assert_eq!(n.next(&c), Ok(1));
    let (_, proof) = digest(&c, login(), request(), &mut n, &TestHash, &mut b()).unwrap();
    assert_eq!(
        proof.verify(&["nextnonce=bad"], None, &TestHash, &mut b()),
        Err(Error::Proof)
    );
    let new = challenge("Digest realm=private,nonce=new,stale=true");
    assert!(n.stale(&new).unwrap());
    assert_eq!(n.next(&new), Ok(1));
    assert_eq!(
        credentials("Digest username=x,username*=other", &mut b()),
        Err(Error::Invalid)
    );
}
