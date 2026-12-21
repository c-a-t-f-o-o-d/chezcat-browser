//! Secure document UUID generation using the existing operating-system CSPRNG.
use crate::navigation::Location;
use std::net::IpAddr;

pub(super) fn secure_context(location: Option<&Location>) -> bool {
    let Some(location) = location else { return false };
    if location.path.is_some() { return true; }
    let Some(url) = &location.url else { return false };
    if url.secure { return true; }
    let host = url.host.as_str();
    host == "localhost" || host.ends_with(".localhost")
        || host.parse::<IpAddr>().is_ok_and(|address| address.is_loopback())
}

pub(super) fn random_uuid() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    crate::random::fill(&mut bytes)?;
    Ok(format_uuid(bytes)?)
}

fn format_uuid(mut bytes: [u8; 16]) -> Result<String, String> {
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut value = String::new();
    value.try_reserve_exact(36).map_err(|_| "Could not reserve Crypto UUID text.")?;
    for (index, byte) in bytes.into_iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) { value.push('-'); }
        value.push(HEX[(byte >> 4) as usize] as char);
        value.push(HEX[(byte & 15) as usize] as char);
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_bytes_set_uuid_v4_version_variant_and_lowercase_text() {
        assert_eq!(format_uuid([0; 16]).unwrap(), "00000000-0000-4000-8000-000000000000");
        assert_eq!(format_uuid([255; 16]).unwrap(), "ffffffff-ffff-4fff-bfff-ffffffffffff");
    }
    #[test]
    fn only_trustworthy_committed_locations_admit_uuid_generation() {
        let home = Location::home();
        let at = |url| crate::navigation::address(url, &home).unwrap();
        assert!(secure_context(Some(&at("https://example.test/page"))));
        assert!(secure_context(Some(&at("http://localhost:8080/page"))));
        assert!(secure_context(Some(&at("http://127.0.0.1/page"))));
        assert!(secure_context(Some(&at("http://[::1]/page"))));
        assert!(!secure_context(Some(&at("http://example.test/page"))));
        assert!(!secure_context(None));
    }
}
