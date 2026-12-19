//! Synthetic resolver and TCP operations only. No external connections.
use super::*;

fn endpoint(ip: &str) -> SocketAddr {
    SocketAddr::new(ip.parse().unwrap(), 443)
}

#[test]
fn public_address_excludes_local_reserved_and_transition_ranges() {
    for ip in [
        "0.0.0.0", "0.2.3.4", "10.1.2.3", "100.64.0.1", "100.127.255.255",
        "127.42.0.1", "169.254.169.254", "172.16.0.1", "172.31.255.255",
        "192.0.0.1", "192.0.2.2", "192.88.99.1", "192.168.1.1",
        "198.18.0.0", "198.19.255.255", "198.51.100.41", "203.0.113.1",
        "224.0.0.1", "239.255.255.254", "240.0.0.1", "255.255.255.255",
        "::", "::1", "::127.0.0.1", "::ffff:127.0.0.1", "::ffff:192.168.1.1",
        "64:ff9b::7f00:1", "64:ff9b:1::1", "100::1", "2001::1", "2001:2::1",
        "2001:1ff::1", "2001:db8::1", "2002:7f00:1::1", "3fff:fff::1",
        "fc00::1", "fdff::1", "fe80::1", "fec0::1", "ff02::1",
    ] {
        assert!(!public_address(&endpoint(ip)), "{ip}");
    }
    for ip in [
        "1.1.1.1", "100.63.255.255", "100.128.0.1", "172.15.255.255",
        "172.32.0.1", "198.20.0.1", "2001:4860:4860::8888", "2606:4700:4700::1111",
    ] {
        assert!(public_address(&endpoint(ip)), "{ip}");
    }
    let mut scoped = endpoint("2606:4700:4700::1111");
    if let SocketAddr::V6(v6) = &mut scoped { v6.set_scope_id(4); }
    assert!(!public_address(&scoped));
}

#[derive(Default)]
struct RecordingConnector(Vec<SocketAddr>);

impl Connector for RecordingConnector {
    type Stream = ();
    fn now(&self) -> Instant { Instant::now() }
    fn attempt(&mut self, address: &SocketAddr, _: Duration) -> io::Result<()> {
        self.0.push(*address);
        Err(io::ErrorKind::ConnectionRefused.into())
    }
    fn configure(&mut self, _: &()) -> Result<(), String> {
        unreachable!("every simulated attempt fails")
    }
}

fn simulate(url: &str, answers: &[SocketAddr], public_only: bool) -> (Vec<SocketAddr>, String) {
    let target = crate::url::parse(url).unwrap().0;
    let mut connector = RecordingConnector::default();
    let ticket = network_trace::Trace::default().begin("GET", url, "document");
    let mut lookups = 0;
    let error = connect_using_policy(
        &target, &AtomicBool::new(false), Instant::now() + Duration::from_secs(5),
        &mut Vec::new(), &ticket, |_, _| {
            lookups += 1;
            Ok(answers.iter().copied())
        }, &mut connector, public_only,
    ).unwrap_err();
    assert_eq!(lookups, usize::from(target.host.parse::<IpAddr>().is_err()));
    (connector.0, error)
}

#[test]
fn public_address_checks_real_candidates_before_every_attempt() {
    let url = "https://request.test/";
    let local = endpoint("127.0.0.1");
    let mapped = endpoint("::ffff:10.1.2.3");
    let v4 = endpoint("1.1.1.1");
    let v6 = endpoint("2606:4700:4700::1111");
    let answers = [mapped, local, v4, v6, v4];
    assert_eq!(simulate(url, &answers, true).0, [v4, v6]);
    assert_eq!(simulate(url, &answers, false).0, [mapped, local, v6, v4]);
    for (target, answers) in [
        (url, &[mapped, local][..]),
        ("https://127.0.0.1/", &[v4][..]),
        ("https://[::1]/", &[v6][..]),
    ] {
        let (attempts, error) = simulate(target, answers, true);
        assert!(attempts.is_empty());
        assert!(error.contains("public network address"), "{error}");
    }
}

#[test]
fn public_address_rejections_count_toward_the_resolver_scan_limit() {
    let mut answers = vec![endpoint("10.0.0.1"); MAX_RESOLVER_SCAN];
    let public = endpoint("1.1.1.1");
    answers.push(public);
    assert!(simulate("https://request.test/", &answers, true).0.is_empty());
    answers.remove(0);
    assert_eq!(simulate("https://request.test/", &answers, true).0, [public]);
}

#[test]
fn lna_address_space_matches_current_nonpublic_table() {
    for ip in ["127.0.0.1", "127.9.8.7", "0.0.0.0", "198.18.0.1",
        "198.19.255.255", "::1", "::", "::ffff:127.0.0.1",
        "::ffff:198.18.0.1"] {
        assert_eq!(lna_address_space(ip.parse().unwrap()), AddressSpace::Loopback, "{ip}");
    }
    for ip in ["0.1.2.3", "10.0.0.1", "100.64.0.1", "100.127.255.255",
        "172.16.0.1", "172.31.255.255", "192.168.1.1", "169.254.2.3",
        "fc00::1", "fdff::1", "fe80::1", "febf::1", "fec0::1",
        "feff::1", "2001:db8::1", "3fff:fff::1", "::ffff:10.0.0.1"] {
        assert_eq!(lna_address_space(ip.parse().unwrap()), AddressSpace::Local, "{ip}");
    }
    for ip in ["1.1.1.1", "100.63.255.255", "100.128.0.1",
        "172.15.255.255", "172.32.0.1", "198.20.0.1", "2001:4860::1",
        "3fff:1000::1", "::ffff:8.8.8.8"] {
        assert_eq!(lna_address_space(ip.parse().unwrap()), AddressSpace::Public, "{ip}");
    }
    assert!(AddressSpace::Loopback < AddressSpace::Local);
    assert!(AddressSpace::Local < AddressSpace::Public);
}
