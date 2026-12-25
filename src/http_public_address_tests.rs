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
        "64:ff9b::7f00:1", "64:ff9b::c0a8:104", "64:ff9b::c000:201", "64:ff9b:1::1", "100::1", "2001::1", "2001:2::1",
        "2001:1ff::1", "2001:db8::1", "2002:7f00:1::1", "3fff:fff::1",
        "fc00::1", "fdff::1", "fe80::1", "fec0::1", "ff02::1",
    ] {
        assert!(!public_address(&endpoint(ip)), "{ip}");
    }
    for ip in [
        "1.1.1.1", "64:ff9b::101:101", "100.63.255.255", "100.128.0.1", "172.15.255.255",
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
fn public_nat64_navigation_accepts_only_embedded_public_ipv4() {
    let url = "https://public.example/";
    let public = endpoint("64:ff9b::101:101");
    let local = endpoint("64:ff9b::c0a8:104");
    let loopback = endpoint("64:ff9b::7f00:1");
    let documentation = endpoint("64:ff9b::c000:201");
    assert_eq!(simulate(url, &[public], true).0, [public]);
    assert_eq!(simulate(url, &[local, loopback, documentation], true).0, []);
    assert_eq!(simulate(url, &[local, public, loopback], true).0, [public]);
    let mut scoped = public;
    if let SocketAddr::V6(v6) = &mut scoped { v6.set_scope_id(7); }
    assert!(simulate(url, &[scoped], true).0.is_empty());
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
    for ip in ["1.1.1.1", "64:ff9b::101:101", "100.63.255.255", "100.128.0.1",
        "172.15.255.255", "172.32.0.1", "198.20.0.1", "2001:4860::1",
        "3fff:1000::1", "::ffff:8.8.8.8"] {
        assert_eq!(lna_address_space(ip.parse().unwrap()), AddressSpace::Public, "{ip}");
    }
    assert!(AddressSpace::Loopback < AddressSpace::Local);
    assert!(AddressSpace::Local < AddressSpace::Public);
}

#[test]
fn ipv4_compatible_alias_requires_lna_before_connector() {
    let target = crate::url::parse("https://alias.example/device").unwrap().0;
    for (ip, class) in [
        ("::c0a8:104", AddressSpace::Local),
        ("::7f00:1", AddressSpace::Loopback),
    ] {
        let peer = endpoint(ip);
        let owner = Arc::new(LocalNetworkAccess::default());
        let access = DocumentAccess {
            owner: owner.clone(),
            origin: crate::url::parse("http://public.example/").unwrap().0.origin(),
            source: AddressSpace::Public,
            generation: 0,
        };
        let trace = network_trace::Trace::default();
        let ticket = trace.begin("GET", &target.display(), "image");
        let mut connector = RecordingConnector::default();
        let error = connect_using_policy_access(&target, &AtomicBool::new(false),
            Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
            |_, _| Ok(std::iter::once(peer)), &mut connector, false,
            Some(&access)).unwrap_err();
        assert!(error.contains("insecure page"), "{ip}: {error}");
        assert!(connector.0.is_empty(), "{ip} reached the connector without LNA");
        assert!(owner.take_prompt().is_none());
        assert_eq!(lna_address_space(peer.ip()), class, "{ip}");
    }
    for (ip, class) in [
        ("::", AddressSpace::Loopback),
        ("::1", AddressSpace::Loopback),
        ("::808:808", AddressSpace::Public),
        ("::ffff:c0a8:104", AddressSpace::Local),
    ] {
        assert_eq!(lna_address_space(ip.parse().unwrap()), class, "{ip}");
    }
    let public = endpoint("::808:808");
    let access = DocumentAccess {
        owner: Arc::new(LocalNetworkAccess::default()),
        origin: crate::url::parse("http://public.example/").unwrap().0.origin(),
        source: AddressSpace::Public,
        generation: 0,
    };
    let trace = network_trace::Trace::default();
    let ticket = trace.begin("GET", &target.display(), "image");
    let mut connector = RecordingConnector::default();
    assert!(connect_using_policy_access(&target, &AtomicBool::new(false),
        Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
        |_, _| Ok(std::iter::once(public)), &mut connector, false,
        Some(&access)).is_err());
    assert_eq!(connector.0, [public], "public embedded IPv4 remains reachable");
}

#[test]
fn local_use_nat64_embedded_private_requires_lna_before_connector() {
    let peer = endpoint("64:ff9b:1:c0a8:1:400::");
    for (ip, class) in [
        ("64:ff9b:1:7f00:0:100::", AddressSpace::Loopback),
        ("64:ff9b:1:c0a8:1:400::", AddressSpace::Local),
        ("64:ff9b:1:c0a8:1:4ff:1:2", AddressSpace::Local),
        ("64:ff9b:1:808:8:800::", AddressSpace::Local),
        ("64:ff9b:1:c0a8:101:400::", AddressSpace::Local),
        ("64:ff9b:2:c0a8:1:400::", AddressSpace::Public),
    ] {
        assert_eq!(lna_address_space(ip.parse().unwrap()), class, "{ip}");
    }
    assert!(!public_address(&peer));
    assert!(!public_address(&endpoint("64:ff9b:1:808:8:800::")));
    let target = crate::url::parse("https://alias.example/device").unwrap().0;
    let owner = Arc::new(LocalNetworkAccess::default());
    let access = DocumentAccess {
        owner: owner.clone(),
        origin: crate::url::parse("http://public.example/").unwrap().0.origin(),
        source: AddressSpace::Public,
        generation: 0,
    };
    let trace = network_trace::Trace::default();
    let ticket = trace.begin("GET", &target.display(), "image");
    let mut connector = RecordingConnector::default();
    let error = connect_using_policy_access(&target, &AtomicBool::new(false),
        Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
        |_, _| Ok(std::iter::once(peer)), &mut connector, false, Some(&access)).unwrap_err();
    assert!(error.contains("insecure page"), "{error}");
    assert!(connector.0.is_empty(), "local-use translated private destination reached connector");
    assert!(owner.take_prompt().is_none());
    let public = endpoint("64:ff9b::808:808");
    let ticket = trace.begin("GET", &target.display(), "image");
    let mut public_connector = RecordingConnector::default();
    assert!(connect_using_policy_access(&target, &AtomicBool::new(false),
        Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
        |_, _| Ok(std::iter::once(public)), &mut public_connector, false, Some(&access)).is_err());
    assert_eq!(public_connector.0, [public], "well-known NAT64 public IPv4 remains reachable");
}

#[test]
fn local_use_nat64_other_prefix_lengths_require_network_admission() {
    // RFC 6052 permits /56, /64 and /96 encodings below the RFC 8215
    // local-use /48. Each encodes 192.168.1.4 or 127.0.0.1.
    for (ip, expected) in [
        ("64:ff9b:1:56c0:a8:104::", AddressSpace::Local),
        ("64:ff9b:1:567f:0:1::", AddressSpace::Loopback),
        ("64:ff9b:1:6400:c0:a801:400::", AddressSpace::Local),
        ("64:ff9b:1:6400:7f:0:100::", AddressSpace::Loopback),
        ("64:ff9b:1:9600:0:0:c0a8:104", AddressSpace::Local),
        ("64:ff9b:1:9600:0:0:7f00:1", AddressSpace::Loopback),
    ] {
        assert_eq!(lna_address_space(ip.parse().unwrap()), expected, "{ip}");
        let target = crate::url::parse("https://alias.example/device").unwrap().0;
        let owner = Arc::new(LocalNetworkAccess::default());
        let access = DocumentAccess {
            owner: owner.clone(),
            origin: crate::url::parse("http://public.example/").unwrap().0.origin(),
            source: AddressSpace::Public,
            generation: 0,
        };
        let trace = network_trace::Trace::default();
        let ticket = trace.begin("GET", &target.display(), "image");
        let mut connector = RecordingConnector::default();
        let error = connect_using_policy_access(&target, &AtomicBool::new(false),
            Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
            |_, _| Ok(std::iter::once(endpoint(ip))), &mut connector, false,
            Some(&access)).unwrap_err();
        assert!(error.contains("insecure page"), "{ip}: {error}");
        assert!(connector.0.is_empty(), "{ip} reached the connector before LNA");
        assert!(owner.take_prompt().is_none());
    }
}

#[test]
fn six_to_four_private_tunnel_requires_lna_before_connector() {
    let peer = endpoint("2002:c0a8:104::1");
    for (ip, class) in [
        ("2002:7f00:1::1", AddressSpace::Loopback),
        ("2002:c0a8:104::1", AddressSpace::Local),
        ("2002:a00:1::1", AddressSpace::Local),
        ("2002:808:808::1", AddressSpace::Public),
        ("2003:c0a8:104::1", AddressSpace::Public),
    ] {
        assert_eq!(lna_address_space(ip.parse().unwrap()), class, "{ip}");
    }
    assert!(!public_address(&peer));
    assert!(!public_address(&endpoint("2002:808:808::1")));
    let target = crate::url::parse("https://alias.example/device").unwrap().0;
    let owner = Arc::new(LocalNetworkAccess::default());
    let access = DocumentAccess {
        owner: owner.clone(),
        origin: crate::url::parse("http://public.example/").unwrap().0.origin(),
        source: AddressSpace::Public,
        generation: 0,
    };
    let trace = network_trace::Trace::default();
    let ticket = trace.begin("GET", &target.display(), "image");
    let mut connector = RecordingConnector::default();
    let error = connect_using_policy_access(&target, &AtomicBool::new(false),
        Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
        |_, _| Ok(std::iter::once(peer)), &mut connector, false, Some(&access)).unwrap_err();
    assert!(error.contains("insecure page"), "{error}");
    assert!(connector.0.is_empty(), "6to4 private tunnel reached connector");
    assert!(owner.take_prompt().is_none());
    let public = endpoint("2002:808:808::1");
    let ticket = trace.begin("GET", &target.display(), "image");
    let mut public_connector = RecordingConnector::default();
    assert!(connect_using_policy_access(&target, &AtomicBool::new(false),
        Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
        |_, _| Ok(std::iter::once(public)), &mut public_connector, false, Some(&access)).is_err());
    assert_eq!(public_connector.0, [public], "public 6to4 endpoint remains reachable");
}

#[test]
fn teredo_embedded_private_endpoint_requires_lna_before_connector() {
    // RFC 4380 places the server IPv4 in bytes 4..8 and the complemented
    // mapped client IPv4 in bytes 12..16.
    let server_local = endpoint("2001:0:7f00:1:0:0:fefe:fefe");
    let client_local = endpoint("2001:0:808:808:0:0:3f57:fefb");
    let public = endpoint("2001:0:808:808:0:0:fefe:fefe");
    for (ip, class) in [
        ("2001:0:7f00:1:0:0:fefe:fefe", AddressSpace::Loopback),
        ("2001:0:808:808:0:0:3f57:fefb", AddressSpace::Local),
        ("2001:0:808:808:0:0:fefe:fefe", AddressSpace::Public),
        ("2001:200:7f00:1:0:0:fefe:fefe", AddressSpace::Public),
    ] {
        assert_eq!(lna_address_space(ip.parse().unwrap()), class, "{ip}");
    }
    for peer in [server_local, client_local] {
        assert!(!public_address(&peer));
        let target = crate::url::parse("https://alias.example/device").unwrap().0;
        let owner = Arc::new(LocalNetworkAccess::default());
        let access = DocumentAccess {
            owner: owner.clone(),
            origin: crate::url::parse("http://public.example/").unwrap().0.origin(),
            source: AddressSpace::Public,
            generation: 0,
        };
        let trace = network_trace::Trace::default();
        let ticket = trace.begin("GET", &target.display(), "image");
        let mut connector = RecordingConnector::default();
        let error = connect_using_policy_access(&target, &AtomicBool::new(false),
            Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
            |_, _| Ok(std::iter::once(peer)), &mut connector, false, Some(&access)).unwrap_err();
        assert!(error.contains("insecure page"), "{error}");
        assert!(connector.0.is_empty(), "private Teredo destination reached connector");
        assert!(owner.take_prompt().is_none());
    }
    assert!(!public_address(&public));
    let target = crate::url::parse("https://alias.example/device").unwrap().0;
    let owner = Arc::new(LocalNetworkAccess::default());
    let access = DocumentAccess {
        owner,
        origin: crate::url::parse("http://public.example/").unwrap().0.origin(),
        source: AddressSpace::Public,
        generation: 0,
    };
    let trace = network_trace::Trace::default();
    let ticket = trace.begin("GET", &target.display(), "image");
    let mut connector = RecordingConnector::default();
    assert!(connect_using_policy_access(&target, &AtomicBool::new(false),
        Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
        |_, _| Ok(std::iter::once(public)), &mut connector, false, Some(&access)).is_err());
    assert_eq!(connector.0, [public], "public Teredo endpoint remains reachable");
}

#[test]
fn non_global_ipv4_answers_require_lna_before_connector() {
    for (ip, class) in [
        ("192.0.0.1", AddressSpace::Local),
        ("192.0.0.8", AddressSpace::Local),
        ("192.0.0.170", AddressSpace::Local),
        ("192.0.2.7", AddressSpace::Local),
        ("192.88.99.2", AddressSpace::Local),
        ("198.51.100.9", AddressSpace::Local),
        ("203.0.113.9", AddressSpace::Local),
        ("224.0.0.1", AddressSpace::Local),
        ("255.255.255.255", AddressSpace::Local),
        ("192.0.0.9", AddressSpace::Public),
        ("192.0.0.10", AddressSpace::Public),
        ("192.31.196.1", AddressSpace::Public),
        ("198.20.0.1", AddressSpace::Public),
    ] {
        assert_eq!(lna_address_space(ip.parse().unwrap()), class, "{ip}");
    }
    let peer = endpoint("192.0.2.7");
    let target = crate::url::parse("https://alias.example/device").unwrap().0;
    let owner = Arc::new(LocalNetworkAccess::default());
    let access = DocumentAccess {
        owner: owner.clone(),
        origin: crate::url::parse("http://public.example/").unwrap().0.origin(),
        source: AddressSpace::Public,
        generation: 0,
    };
    let trace = network_trace::Trace::default();
    let ticket = trace.begin("GET", &target.display(), "image");
    let mut connector = RecordingConnector::default();
    let error = connect_using_policy_access(&target, &AtomicBool::new(false),
        Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
        |_, _| Ok(std::iter::once(peer)), &mut connector, false, Some(&access)).unwrap_err();
    assert!(error.contains("insecure page"), "{error}");
    assert!(connector.0.is_empty(), "non-global IPv4 destination reached connector");
    assert!(owner.take_prompt().is_none());
    let public = endpoint("192.0.0.9");
    let ticket = trace.begin("GET", &target.display(), "image");
    let mut public_connector = RecordingConnector::default();
    assert!(connect_using_policy_access(&target, &AtomicBool::new(false),
        Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
        |_, _| Ok(std::iter::once(public)), &mut public_connector, false, Some(&access)).is_err());
    assert_eq!(public_connector.0, [public], "globally reachable IPv4 remains eligible");
}

#[test]
fn non_global_ipv6_answers_require_lna_before_connector() {
    let target = crate::url::parse("https://alias.example/resource").unwrap().0;
    let owner = Arc::new(LocalNetworkAccess::default());
    let access = DocumentAccess {
        owner: owner.clone(),
        origin: crate::url::parse("http://public.example/").unwrap().0.origin(),
        source: AddressSpace::Public,
        generation: 0,
    };
    for ip in ["100::1", "100:0:0:1::1", "2001:2::1", "5f00::1"] {
        let peer = endpoint(ip);
        let trace = network_trace::Trace::default();
        let ticket = trace.begin("GET", &target.display(), "image");
        let mut connector = RecordingConnector::default();
        let error = connect_using_policy_access(&target, &AtomicBool::new(false),
            Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
            |_, _| Ok(std::iter::once(peer)), &mut connector, false, Some(&access)).unwrap_err();
        assert!(error.contains("insecure page"), "{ip}: {error}");
        assert!(connector.0.is_empty(), "{ip} reached connector without LNA admission");
        assert!(owner.take_prompt().is_none());
        assert_eq!(lna_address_space(peer.ip()), AddressSpace::Local, "{ip}");
    }
    for ip in ["2001:3::1", "2001:20::1", "2606:4700:4700::1111"] {
        assert_eq!(lna_address_space(ip.parse().unwrap()), AddressSpace::Public, "{ip}");
    }
    let public = endpoint("2001:20::1");
    let trace = network_trace::Trace::default();
    let ticket = trace.begin("GET", &target.display(), "image");
    let mut connector = RecordingConnector::default();
    assert!(connect_using_policy_access(&target, &AtomicBool::new(false),
        Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
        |_, _| Ok(std::iter::once(public)), &mut connector, false, Some(&access)).is_err());
    assert_eq!(connector.0, [public], "globally reachable IPv6 remains eligible");
}

#[test]
fn ipv6_multicast_answers_require_lna_before_connector() {
    let target = crate::url::parse("https://alias.example/resource").unwrap().0;
    for ip in ["ff02::1", "ff05::1", "ff0e::1"] {
        let peer = endpoint(ip);
        let owner = Arc::new(LocalNetworkAccess::default());
        let access = DocumentAccess {
            owner: owner.clone(),
            origin: crate::url::parse("http://public.example/").unwrap().0.origin(),
            source: AddressSpace::Public,
            generation: 0,
        };
        let trace = network_trace::Trace::default();
        let ticket = trace.begin("GET", &target.display(), "image");
        let mut connector = RecordingConnector::default();
        let error = connect_using_policy_access(&target, &AtomicBool::new(false),
            Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
            |_, _| Ok(std::iter::once(peer)), &mut connector, false,
            Some(&access)).unwrap_err();
        assert!(error.contains("insecure page"), "{ip}: {error}");
        assert!(connector.0.is_empty(), "{ip} reached the connector without LNA");
        assert!(owner.take_prompt().is_none());
        assert_eq!(lna_address_space(peer.ip()), AddressSpace::Local, "{ip}");
        assert!(!public_address(&peer));
    }
    let public = endpoint("2606:4700:4700::1111");
    assert_eq!(lna_address_space(public.ip()), AddressSpace::Public);
}

#[test]
fn ietf_protocol_ipv6_remainder_requires_lna_with_global_exceptions() {
    let target = crate::url::parse("https://alias.example/resource").unwrap().0;
    let owner = Arc::new(LocalNetworkAccess::default());
    let access = DocumentAccess {
        owner: owner.clone(),
        origin: crate::url::parse("http://public.example/").unwrap().0.origin(),
        source: AddressSpace::Public,
        generation: 0,
    };
    for ip in ["2001:1::4", "2001:5::1", "2001:10::1", "2001:100::1",
        "2001:1ff::1", "2001:1f::1", "2001:30::1", "2001:3f::1"] {
        let peer = endpoint(ip);
        let trace = network_trace::Trace::default();
        let ticket = trace.begin("GET", &target.display(), "image");
        let mut connector = RecordingConnector::default();
        let error = connect_using_policy_access(&target, &AtomicBool::new(false),
            Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
            |_, _| Ok(std::iter::once(peer)), &mut connector, false, Some(&access)).unwrap_err();
        assert!(error.contains("insecure page"), "{ip}: {error}");
        assert!(connector.0.is_empty(), "{ip} reached connector without LNA admission");
        assert!(owner.take_prompt().is_none());
        assert_eq!(lna_address_space(peer.ip()), AddressSpace::Local, "{ip}");
    }
    for ip in ["2001:1::1", "2001:1::2", "2001:1::3", "2001:3::1",
        "2001:4:112::1", "2001:20::1", "2001:2f::1", "2001:200::1"] {
        assert_eq!(lna_address_space(ip.parse().unwrap()), AddressSpace::Public, "{ip}");
    }
    let public = endpoint("2001:1::3");
    let trace = network_trace::Trace::default();
    let ticket = trace.begin("GET", &target.display(), "image");
    let mut connector = RecordingConnector::default();
    assert!(connect_using_policy_access(&target, &AtomicBool::new(false),
        Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
        |_, _| Ok(std::iter::once(public)), &mut connector, false, Some(&access)).is_err());
    assert_eq!(connector.0, [public], "globally reachable anycast remains eligible");
}

#[test]
fn nat64_embedded_ipv4_preserves_lna_classes_before_socket_attempt() {
    for (ip, class) in [
        ("64:ff9b::7f00:1", AddressSpace::Loopback),
        ("64:ff9b::c0a8:104", AddressSpace::Local),
        ("64:ff9b::a00:1", AddressSpace::Local),
        ("64:ff9b::808:808", AddressSpace::Public),
        ("64:ff9c::c0a8:104", AddressSpace::Public),
        ("64:ff9b:0:0:0:1:c0a8:104", AddressSpace::Public),
    ] {
        assert_eq!(lna_address_space(ip.parse().unwrap()), class, "{ip}");
    }
    let target = crate::url::parse("https://alias.example/resource").unwrap().0;
    let owner = Arc::new(LocalNetworkAccess::default());
    let access = DocumentAccess {
        owner: owner.clone(),
        origin: crate::url::parse("http://public.example/").unwrap().0.origin(),
        source: AddressSpace::Public,
        generation: 0,
    };
    for ip in ["64:ff9b::7f00:1", "64:ff9b::c0a8:104"] {
        let peer = endpoint(ip);
        let trace = network_trace::Trace::default();
        let ticket = trace.begin("GET", &target.display(), "image");
        let mut connector = RecordingConnector::default();
        let error = connect_using_policy_access(&target, &AtomicBool::new(false),
            Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
            |_, _| Ok(std::iter::once(peer)), &mut connector, false, Some(&access)).unwrap_err();
        assert!(error.contains("insecure page"), "{ip}: {error}");
        assert!(connector.0.is_empty(), "{ip} reached connector without LNA admission");
        assert!(owner.take_prompt().is_none());
    }
    let public = endpoint("64:ff9b::808:808");
    let trace = network_trace::Trace::default();
    let ticket = trace.begin("GET", &target.display(), "image");
    let mut connector = RecordingConnector::default();
    assert!(connect_using_policy_access(&target, &AtomicBool::new(false),
        Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
        |_, _| Ok(std::iter::once(public)), &mut connector, false, Some(&access)).is_err());
    assert_eq!(connector.0, [public], "public NAT64 destination remains reachable");
}
#[test]
fn local_network_socket_admission_denies_insecure_sources_and_requires_native_grant() {
    let target = crate::url::parse("https://alias.example/device").unwrap().0;
    let local = endpoint("192.168.1.4");
    let insecure = DocumentAccess {
        owner: Arc::new(LocalNetworkAccess::default()),
        origin: crate::url::parse("http://public.example/").unwrap().0.origin(),
        source: AddressSpace::Public,
        generation: 0,
    };
    let attempt = |access: &DocumentAccess, connector: &mut RecordingConnector| {
        let trace = network_trace::Trace::default();
        let ticket = trace.begin("GET", &target.display(), "image");
        connect_using_policy_access(&target, &AtomicBool::new(false),
            Instant::now() + Duration::from_secs(3), &mut Vec::new(), &ticket,
            |_, _| Ok(std::iter::once(local)), connector, false, Some(access))
    };
    let mut connector = RecordingConnector::default();
    let error = attempt(&insecure, &mut connector).unwrap_err();
    assert!(error.contains("insecure page"), "{error}");
    assert!(connector.0.is_empty(), "insecure source opened a private socket");
    assert!(insecure.owner.take_prompt().is_none());

    let owner = Arc::new(LocalNetworkAccess::default());
    let secure = DocumentAccess {
        owner: owner.clone(),
        origin: crate::url::parse("https://public.example/").unwrap().0.origin(),
        source: AddressSpace::Public,
        generation: owner.activate_document(),
    };
    let (tx, rx) = std::sync::mpsc::channel();
    owner.set_wake(Arc::new(move || { let _ = tx.send(()); }));
    std::thread::scope(|scope| {
        let pending = scope.spawn(|| {
            let mut connector = RecordingConnector::default();
            let result = attempt(&secure, &mut connector);
            (result, connector.0)
        });
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let prompt = owner.take_prompt().unwrap();
        assert_eq!(prompt.target, AddressSpace::Local);
        assert_eq!(prompt.origin.to_string(), "https://public.example");
        owner.confirm(prompt.token, false);
        let (result, addresses) = pending.join().unwrap();
        assert!(result.unwrap_err().contains("permission was denied"));
        assert!(addresses.is_empty(), "denied request reached the socket connector");
    });
    let mut connector = RecordingConnector::default();
    assert!(attempt(&secure, &mut connector).unwrap_err().contains("permission was denied"));
    assert!(connector.0.is_empty());
    assert!(owner.revoke_all());
    std::thread::scope(|scope| {
        let pending = scope.spawn(|| {
            let mut connector = RecordingConnector::default();
            let result = attempt(&secure, &mut connector);
            (result, connector.0)
        });
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let prompt = owner.take_prompt().unwrap();
        owner.confirm(prompt.token, true);
        let (result, addresses) = pending.join().unwrap();
        assert!(result.is_err(), "mock connector always refuses TCP");
        assert_eq!(addresses, [local], "grant must reach the exact resolved IP");
    });
    let mut connector = RecordingConnector::default();
    let _ = attempt(&secure, &mut connector);
    assert_eq!(connector.0, [local], "current grant permits another request");
    owner.retire_document();
    let mut connector = RecordingConnector::default();
    assert!(attempt(&secure, &mut connector).unwrap_err().contains("retired"));
    assert!(connector.0.is_empty(), "old document authority cannot reuse its grant");
    assert!(owner.revoke_all());
}

#[test]
fn stale_document_trace_cannot_rebind_after_navigation() {
    let owner = Arc::new(LocalNetworkAccess::default());
    let trace = network_trace::Trace::default();
    trace.set_local_network_owner(owner.clone()).unwrap();
    owner.retire_document();
    let source = crate::url::parse("https://public.example/").unwrap().0;
    assert!(trace.bind_document_address(source.origin(), AddressSpace::Public).unwrap_err().contains("retired"));
    assert!(trace.document_access(false).is_err());
}

#[test]
fn local_network_cancelled_or_timed_out_request_leaves_no_grantable_prompt() {
    let owner = Arc::new(LocalNetworkAccess::default());
    let origin = crate::url::parse("https://public.example/").unwrap().0;
    let cancel = AtomicBool::new(false);
    let generation = owner.activate_document();
    let error = owner.check(generation, &origin.origin(), AddressSpace::Public, AddressSpace::Local,
        &cancel, (Instant::now() + Duration::from_millis(20)).into()).unwrap_err();
    assert!(error.contains("timed out"));
    assert!(owner.take_prompt().is_none());
    let (tx, rx) = std::sync::mpsc::channel();
    owner.set_wake(Arc::new(move || { let _ = tx.send(()); }));
    std::thread::scope(|scope| {
        let pending = scope.spawn(|| owner.check(generation, &origin.origin(), AddressSpace::Public, AddressSpace::Local,
            &cancel, (Instant::now() + Duration::from_secs(2)).into()));
        rx.recv_timeout(Duration::from_secs(1)).unwrap();
        cancel.store(true, Ordering::Release);
        assert!(pending.join().unwrap().unwrap_err().contains("cancelled"));
    });
    assert!(owner.take_prompt().is_none());
}
