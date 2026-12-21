//! Bounded serial dual-stack fallback. The OS supplies destination preference;
//! RFC 8305 sections 4-5 inform interleaving and fallback opportunity. This is
//! not concurrent Happy Eyeballs or an asynchronous DNS implementation.
use super::*;

#[cfg(test)]
#[path = "http_dual_stack_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "http_public_address_tests.rs"]
mod public_address_tests;

const MAX_RESOLVER_SCAN: usize = 256;
const MAX_CONNECT_CANDIDATES: usize = 8;

struct Candidates {
    addresses: Vec<SocketAddr>,
    scanned: usize,
    observed_v4: usize,
    observed_v6: usize,
    retained_v4: usize,
    retained_v6: usize,
    scan_limited: bool,
    selection_limited: bool,
    family_limited: bool,
    attempt_limited: bool,
}

impl Candidates {
    fn scan_status(&self) -> &'static str {
        if self.scan_limited { "limit reached (remaining unknown)" } else { "complete" }
    }

    fn selection_status(&self) -> &'static str {
        if self.selection_limited { "limited (candidates omitted)" } else { "complete" }
    }
}

// Local Network Access uses its own address-space table. This is distinct
// from the stricter public-only navigation subset below.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) enum AddressSpace { Loopback, Local, Public }

fn well_known_nat64_ipv4(ip: std::net::Ipv6Addr) -> Option<std::net::Ipv4Addr> {
    let segments = ip.segments();
    if segments[..6] != [0x0064, 0xff9b, 0, 0, 0, 0] {
        return None;
    }
    let high = segments[6];
    let low = segments[7];
    Some(std::net::Ipv4Addr::new(
        (high >> 8) as u8, high as u8, (low >> 8) as u8, low as u8,
    ))
}

fn local_use_nat64_space(ip: std::net::Ipv6Addr) -> Option<AddressSpace> {
    let bytes = ip.octets();
    if bytes[..6] != [0, 0x64, 0xff, 0x9b, 0, 1] {
        return None;
    }
    // RFC 8215 reserves the whole /48 for local use. The more-specific
    // translator prefix is not encoded in the address, so an unrecognized
    // member cannot safely be classified Public.
    //
    // RFC 6052 permits /48, /56, /64 and /96 encodings within this /48.
    // Inspect each possible embedded IPv4 value for loopback precedence;
    // ambiguity only makes admission stricter. The reserved u octet must be
    // zero for these encodings. Zero IPv4 is not a usable translated peer.
    if bytes[8] == 0 {
        for octets in [
            [bytes[6], bytes[7], bytes[9], bytes[10]],
            [bytes[7], bytes[9], bytes[10], bytes[11]],
            [bytes[9], bytes[10], bytes[11], bytes[12]],
            [bytes[12], bytes[13], bytes[14], bytes[15]],
        ] {
            if octets != [0; 4]
                && lna_address_space(IpAddr::V4(std::net::Ipv4Addr::from(octets)))
                    == AddressSpace::Loopback
            {
                return Some(AddressSpace::Loopback);
            }
        }
    }
    Some(AddressSpace::Local)
}

// RFC 4380 encodes a Teredo server IPv4 in bits 32..63 and the
// complemented mapped client IPv4 in bits 96..127. Either endpoint can make
// the tunnel less public than its outer IPv6 address suggests.
fn teredo_address_space(ip: std::net::Ipv6Addr) -> Option<AddressSpace> {
    let bytes = ip.octets();
    if bytes[..4] != [0x20, 0x01, 0, 0] {
        return None;
    }
    let server = std::net::Ipv4Addr::new(bytes[4], bytes[5], bytes[6], bytes[7]);
    let client = std::net::Ipv4Addr::new(
        !bytes[12], !bytes[13], !bytes[14], !bytes[15],
    );
    Some(lna_address_space(IpAddr::V4(server)).min(lna_address_space(IpAddr::V4(client))))
}

fn six_to_four_ipv4(ip: std::net::Ipv6Addr) -> Option<std::net::Ipv4Addr> {
    let segments = ip.segments();
    // RFC 3056 embeds the IPv4 tunnel endpoint immediately after 2002::/16.
    if segments[0] != 0x2002 {
        return None;
    }
    Some(std::net::Ipv4Addr::new(
        (segments[1] >> 8) as u8,
        segments[1] as u8,
        (segments[2] >> 8) as u8,
        segments[2] as u8,
    ))
}

pub(super) fn lna_address_space(address: IpAddr) -> AddressSpace {
    match address {
        IpAddr::V4(ip) => match ip.octets() {
            [127, ..] | [0, 0, 0, 0] | [198, 18 | 19, ..] => AddressSpace::Loopback,
            // Two protocol-assignment anycast addresses remain globally
            // reachable even though the rest of 192.0.0.0/24 is not.
            [192, 0, 0, 9 | 10] => AddressSpace::Public,
            [0 | 10, ..] | [100, 64..=127, ..] | [169, 254, ..]
                | [172, 16..=31, ..] | [192, 168, ..]
                | [192, 0, 0 | 2, _] | [192, 88, 99, _]
                | [198, 51, 100, _] | [203, 0, 113, _]
                | [224..=255, ..] => AddressSpace::Local,
            _ => AddressSpace::Public,
        },
        IpAddr::V6(ip) => {
            // Preserve the native IPv6 special addresses before decoding
            // deprecated IPv4-compatible forms (::a.b.c.d).
            if ip.is_unspecified() || ip.is_loopback() {
                return AddressSpace::Loopback;
            }
            if let Some(embedded) = ip.to_ipv4() {
                // Rust accepts both IPv4-compatible and IPv4-mapped forms.
                // Apply the same admission class as their actual IPv4 peer.
                return lna_address_space(IpAddr::V4(embedded));
            }
            // Recognize local-use translation before general IPv6 ranges.
            // Even an unknown more-specific format needs LNA admission.
            if let Some(space) = local_use_nat64_space(ip) {
                return space;
            }
            if let Some(space) = teredo_address_space(ip) {
                return space;
            }
            // The well-known NAT64 /96 and 6to4 forms embed IPv4 endpoints.
            if let Some(embedded) = well_known_nat64_ipv4(ip)
                .or_else(|| six_to_four_ipv4(ip))
            {
                return lna_address_space(IpAddr::V4(embedded));
            }
            let segments = ip.segments();
            let [first, second, third, fourth, ..] = segments;
            // The IETF protocol-assignment /23 is non-global unless a
            // specific allocation says otherwise. Teredo was classified
            // above from its embedded IPv4 endpoints.
            let globally_reachable_protocol = matches!(segments,
                [0x2001, 1, 0, 0, 0, 0, 0, 1..=3]
                    | [0x2001, 3, ..]
                    | [0x2001, 4, 0x0112, ..]
                    | [0x2001, 0x0020..=0x003f, ..]);
            // IANA marks the discard/dummy prefixes, benchmarking /48 and
            // SRv6 SID /16 non-global. A public page must still pass local
            // network admission before it reaches these destinations.
            if (first == 0x0100 && second == 0 && third == 0 && fourth <= 1)
                || (first == 0x2001 && second == 2 && third == 0)
                || first == 0x5f00
                // IPv6 multicast has group scope, never a public unicast peer.
                || first >= 0xff00
                || (first == 0x2001 && second <= 0x01ff && !globally_reachable_protocol)
                || (0xfc00..=0xfdff).contains(&first)
                || (0xfe80..=0xfebf).contains(&first)
                || (0xfec0..=0xfeff).contains(&first)
                || (first == 0x2001 && second == 0x0db8)
                || (first == 0x3fff && second <= 0x0fff)
            {
                AddressSpace::Local
            } else {
                AddressSpace::Public
            }
        }
    }
}

// Conservative global unicast subset for automatic cross-origin navigation.
// Exclude special-use blocks in full, including protocol and transition
// prefixes. See the IANA IPv4 and IPv6 Special-Purpose Address Registries.
fn public_address(address: &SocketAddr) -> bool {
    match address {
        SocketAddr::V4(socket) => !matches!(
            socket.ip().octets(),
            [0 | 10 | 127 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 0, 0 | 2, _]
                | [192, 88, 99, _]
                | [192, 168, ..]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
        ),
        SocketAddr::V6(socket) => {
            // Require unscoped 2000::/3 for native IPv6, or a well-known NAT64
            // address embedding an IPv4 destination in the conservative public set.
            if socket.scope_id() != 0 {
                return false;
            }
            // The WKP /96 embeds one IPv4 destination. Apply the same
            // conservative public-only IPv4 table used for direct answers.
            if let Some(embedded) = well_known_nat64_ipv4(*socket.ip()) {
                return public_address(&SocketAddr::new(IpAddr::V4(embedded), socket.port()));
            }
            let [first, second, ..] = socket.ip().segments();
            (0x2000..=0x3fff).contains(&first)
                && !matches!((first, second),
                    (0x2001, 0..=0x01ff | 0x0db8) | (0x2002, _) | (0x3fff, 0..=0x0fff))
        }
    }
}

#[cfg(test)]
fn select_addresses(
    addresses: impl Iterator<Item = SocketAddr>,
    guard: impl FnMut() -> Result<(), String>,
) -> Result<Candidates, String> {
    select_addresses_with_policy(addresses, guard, false)
}

fn select_addresses_with_policy(
    mut addresses: impl Iterator<Item = SocketAddr>,
    mut guard: impl FnMut() -> Result<(), String>,
    public_only: bool,
) -> Result<Candidates, String> {
    let mut ipv4 = Vec::new();
    let mut ipv6 = Vec::new();
    let mut preferred_v6 = None;
    let mut result = Candidates {
        addresses: Vec::new(), scanned: 0, observed_v4: 0, observed_v6: 0,
        retained_v4: 0, retained_v6: 0, scan_limited: true,
        selection_limited: false, family_limited: false, attempt_limited: false,
    };
    // Scan work is bounded independently of storage. In particular, filling one
    // family never stops the scan before a later alternative can be retained.
    for _ in 0..MAX_RESOLVER_SCAN {
        guard()?;
        let Some(address) = addresses.next() else {
            result.scan_limited = false;
            break;
        };
        result.scanned += 1;
        let v6 = address.is_ipv6();
        let family = if v6 {
            result.observed_v6 += 1;
            &mut ipv6
        } else {
            result.observed_v4 += 1;
            &mut ipv4
        };
        // Charge every answer against the scan limit, even rejected ones.
        // TCP retries use only these exact socket addresses, without a second lookup.
        if public_only && !public_address(&address) { continue; }
        preferred_v6.get_or_insert(v6);
        if !family.contains(&address) {
            if family.len() < MAX_CONNECT_CANDIDATES {
                family.push(address);
            } else {
                result.family_limited = true;
            }
        }
    }
    guard()?;
    // No extra iterator probe at the scan limit: even exactly 256 answers are
    // conservatively reported as remaining-unknown, never exhaustive resolution.
    let (first, second) = if preferred_v6 == Some(true) { (&ipv6, &ipv4) } else { (&ipv4, &ipv6) };
    for index in 0..MAX_CONNECT_CANDIDATES {
        for family in [first, second] {
            if let Some(address) = family.get(index) {
                if result.addresses.len() < MAX_CONNECT_CANDIDATES {
                    result.addresses.push(*address);
                }
            }
        }
    }
    result.retained_v4 = ipv4.len();
    result.retained_v6 = ipv6.len();
    result.attempt_limited = ipv4.len() + ipv6.len() > result.addresses.len();
    result.selection_limited = result.family_limited || result.attempt_limited;
    Ok(result)
}

fn error_fields(error: &io::Error) -> String {
    // Error Display can contain caller-supplied strings. Keep diagnostics bounded
    // and independent of addresses, URL values, cookies and local paths.
    format!("kind={:?}; os_code={}", error.kind(), error.raw_os_error().map_or("none".into(), |code| code.to_string()))
}

trait Connector {
    type Stream;
    fn now(&self) -> Instant;
    fn attempt(&mut self, address: &SocketAddr, timeout: Duration) -> io::Result<Self::Stream>;
    fn configure(&mut self, stream: &Self::Stream) -> Result<(), String>;
}

struct NativeConnector;
impl Connector for NativeConnector {
    type Stream = TcpStream;
    fn now(&self) -> Instant { Instant::now() }
    fn attempt(&mut self, address: &SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
        // This owns at most one blocking connect. std closes its socket on a
        // failed timeout; returned streams remain owned and drop on later error.
        TcpStream::connect_timeout(address, timeout)
    }
    fn configure(&mut self, stream: &TcpStream) -> Result<(), String> {
        // Preserve prompt TLS/form writes and bounded reads/writes.
        stream.set_nodelay(true).map_err(|error| format!("Cannot disable TCP send delay: {error}"))?;
        stream.set_read_timeout(Some(POLL_TIMEOUT)).map_err(|error| format!("Cannot set HTTP read timeout: {error}"))?;
        stream.set_write_timeout(Some(POLL_TIMEOUT)).map_err(|error| format!("Cannot set HTTP write timeout: {error}"))?;
        Ok(())
    }
}

fn connect_candidates<'a, C: Connector>(
    candidates: &Candidates,
    cancel: &AtomicBool,
    deadline: impl Into<Deadline<'a>>,
    events: &mut Vec<String>,
    connector: &mut C,
) -> Result<C::Stream, String> {
    connect_candidates_authorized(candidates, cancel, deadline, events, connector, |_| Ok(()))
}

fn connect_candidates_authorized<'a, C: Connector>(
    candidates: &Candidates,
    cancel: &AtomicBool,
    deadline: impl Into<Deadline<'a>>,
    events: &mut Vec<String>,
    connector: &mut C,
    mut authorize: impl FnMut(&SocketAddr) -> Result<(), String>,
) -> Result<C::Stream, String> {
    let deadline = deadline.into();
    let started = connector.now();
    let mut attempts = 0;
    let mut attempted_v4 = 0;
    let mut attempted_v6 = 0;
    let result = (|| {
        check_at(cancel, deadline, connector.now())?;
        let mut last = None;
        'candidates: for (index, address) in candidates.addresses.iter().take(MAX_CONNECT_CANDIDATES).enumerate() {
            let now = connector.now();
            check_at(cancel, deadline, now)?;
            let remaining = deadline.hard.saturating_duration_since(now);
            let alternative_pending = candidates.addresses[index + 1..].iter().any(|next| next.is_ipv6() != address.is_ipv6());
            // A slow preferred attempt must leave an alternative family time.
            // Keep the existing 2s ceiling for each candidate and its retries.
            let available = if alternative_pending { remaining / 2 } else { remaining };
            let candidate_end = now + CONNECT_TIMEOUT.min(available);
            let untried = candidates.addresses.len().min(MAX_CONNECT_CANDIDATES) - index - 1;
            let script_deadline = || deadline.script.and_then(ScriptTimeout::deadline);
            while attempts < MAX_CONNECT_CANDIDATES {
                let attempt_started = connector.now();
                check_at(cancel, deadline, attempt_started)?;
                if let Err(error) = authorize(address) {
                    last = Some(error);
                    continue 'candidates;
                }
                let script_end = script_deadline();
                let attempt_end = script_end.map_or(candidate_end, |end| end.min(candidate_end));
                let timeout = attempt_end.saturating_duration_since(attempt_started);
                if timeout.is_zero() {
                    return Err("HTTP request timed out.".into());
                }
                attempts += 1;
                let family = if address.is_ipv6() { attempted_v6 += 1; "IPv6" } else { attempted_v4 += 1; "IPv4" };
                let connected = connector.attempt(address, timeout);
                let completed = connector.now();
                let outcome = match &connected {
                    Ok(_) => "connected".to_owned(),
                    Err(error) => format!("failed; {}", error_fields(&error)),
                };
                events.push(format!("TCP attempt: index={attempts}; family={family}; elapsed={} ms; budget={} ms; outcome={outcome}",
                    completed.saturating_duration_since(attempt_started).as_millis(), timeout.as_millis()));
                // A socket returned after cancellation or expiration is dropped.
                check_at(cancel, deadline, completed)?;
                match connected {
                    Ok(stream) => {
                        connector.configure(&stream)?;
                        check_at(cancel, deadline, connector.now())?;
                        return Ok(stream);
                    }
                    Err(error) => {
                        last = Some(format!("family={family}; {}", error_fields(&error)));
                        // std used the earlier script deadline on this call. If
                        // JS extended or cleared it, use the remaining window
                        // for this candidate. Keep one attempt for every
                        // remaining address in the original fallback order.
                        let extended = script_end.is_some_and(|old| old < candidate_end
                            && script_deadline().is_none_or(|new| new > old));
                        if error.kind() != io::ErrorKind::TimedOut
                            || !extended
                            || completed < attempt_end
                            || completed >= candidate_end
                            || attempts + untried >= MAX_CONNECT_CANDIDATES
                        {
                            break;
                        }
                    }
                }
            }
            if attempts == MAX_CONNECT_CANDIDATES {
                break;
            }
        }
        check_at(cancel, deadline, connector.now())?;
        match last {
            Some(last) => Err(format!("HTTP connection failed after {attempts} bounded attempts; IPv4 attempts={attempted_v4}; IPv6 attempts={attempted_v6}; last attempt: {last}; resolver scan={}; selection={}", candidates.scan_status(), candidates.selection_status())),
            None => Err("The host has no usable network address.".into()),
        }
    })();
    events.push(format!("Connection timing: TCP connect={} ms; attempts={attempts}; outcome={}; IPv4 attempts={attempted_v4}; IPv6 attempts={attempted_v6}",
        connector.now().saturating_duration_since(started).as_millis(), if result.is_ok() { "connected" } else { "failed" }));
    result
}

#[cfg(test)]
fn connect_using<'a, I, R, C>(
    url: &HttpUrl,
    cancel: &AtomicBool,
    deadline: impl Into<Deadline<'a>>,
    events: &mut Vec<String>,
    trace: &network_trace::Ticket,
    resolve: R,
    connector: &mut C,
) -> Result<C::Stream, String>
where
    I: Iterator<Item = SocketAddr>,
    R: FnOnce(&str, u16) -> io::Result<I>,
    C: Connector,
{
    connect_using_policy(url, cancel, deadline, events, trace, resolve, connector, false)
}

#[allow(clippy::too_many_arguments)]
fn connect_using_policy<'a, I, R, C>(
    url: &HttpUrl,
    cancel: &AtomicBool,
    deadline: impl Into<Deadline<'a>>,
    events: &mut Vec<String>,
    trace: &network_trace::Ticket,
    resolve: R,
    connector: &mut C,
    public_only: bool,
) -> Result<C::Stream, String>
where
    I: Iterator<Item = SocketAddr>,
    R: FnOnce(&str, u16) -> io::Result<I>,
    C: Connector,
{
    connect_using_policy_access(url, cancel, deadline, events, trace, resolve, connector, public_only, None)
}

#[allow(clippy::too_many_arguments)]
fn connect_using_policy_access<'a, I, R, C>(
    url: &HttpUrl,
    cancel: &AtomicBool,
    deadline: impl Into<Deadline<'a>>,
    events: &mut Vec<String>,
    trace: &network_trace::Ticket,
    resolve: R,
    connector: &mut C,
    public_only: bool,
    access: Option<&DocumentAccess>,
) -> Result<C::Stream, String>
where
    I: Iterator<Item = SocketAddr>,
    R: FnOnce(&str, u16) -> io::Result<I>,
    C: Connector,
{
    let deadline = deadline.into();
    check_at(cancel, deadline, connector.now())?;
    let started = connector.now();
    let literal = url.host.parse::<IpAddr>();
    if literal.is_err() { trace.phase(PhaseKind::Dns); }
    // Synchronous OS resolution can still block. No detached resolver threads
    // are created. Recheck cancellation/deadline before enumerating or connecting.
    let candidates = match literal {
        Ok(ip) => select_addresses_with_policy(std::iter::once(SocketAddr::new(ip, url.port)), || check_at(cancel, deadline, connector.now()), public_only),
        Err(_) => {
            let resolved = resolve(url.host.as_str(), url.port);
            check_at(cancel, deadline, connector.now()).and_then(|_| {
                resolved.map_err(|error| format!("DNS lookup failed: {}", error_fields(&error)))
                    .and_then(|addresses| select_addresses_with_policy(addresses, || check_at(cancel, deadline, connector.now()), public_only))
            })
        }
    };
    // Mid-enumeration cancellation loses the partial plan. Unknown statistics
    // must stay unknown, rather than falsely reporting zero or unhit caps.
    let plan = candidates.as_ref().ok();
    let number = |value: Option<usize>| value.map_or("unavailable".into(), |value| value.to_string());
    let flag = |value: Option<bool>| value.map_or("unavailable".into(), |value| value.to_string());
    let count = |v6| number(plan.map(|plan| plan.addresses.iter().filter(|address| address.is_ipv6() == v6).count()));
    events.push(format!("Connection timing: DNS lookup={} ms; outcome={}; address candidates={}; IPv4 candidates={}; IPv6 candidates={}; observed IPv4={}; observed IPv6={}; retained unique IPv4={}; retained unique IPv6={}; scanned={}; scan={}; selection={}; family cap reached={}; attempt cap reached={}",
        connector.now().saturating_duration_since(started).as_millis(),
        if candidates.is_err() { "failed" } else if literal.is_ok() { "skipped (literal address)" } else { "resolved" },
        number(plan.map(|plan| plan.addresses.len())), count(false), count(true),
        number(plan.map(|plan| plan.observed_v4)), number(plan.map(|plan| plan.observed_v6)),
        number(plan.map(|plan| plan.retained_v4)), number(plan.map(|plan| plan.retained_v6)),
        number(plan.map(|plan| plan.scanned)), candidates.as_ref().map_or("unavailable", Candidates::scan_status),
        candidates.as_ref().map_or("unavailable", Candidates::selection_status),
        flag(plan.map(|plan| plan.family_limited)), flag(plan.map(|plan| plan.attempt_limited))));
    trace.end_phase();
    let candidates = candidates?;
    if public_only && candidates.addresses.is_empty() {
        return Err("Automatic cross-origin navigation requires a public network address.".into());
    }
    trace.phase(PhaseKind::Connect);
    let result = connect_candidates_authorized(&candidates, cancel, deadline, events, connector,
        |address| match access {
            Some(access) => access.check(address.ip(), cancel, deadline),
            None => Ok(()),
        });
    trace.end_phase();
    result
}

pub(super) fn connect(
    url: &HttpUrl,
    cancel: &AtomicBool,
    deadline: Deadline<'_>,
    events: &mut Vec<String>,
    trace: &network_trace::Ticket,
    public_only: bool,
    access: Option<&DocumentAccess>,
) -> Result<TcpStream, String> {
    // Only transport addresses vary. The caller retains the original URL and
    // hostname for TLS/SNI/certificates, Host, origins, cookies and redirects.
    connect_using_policy_access(url, cancel, deadline, events, trace,
        |host, port| (host, port).to_socket_addrs(), &mut NativeConnector, public_only, access)
}
