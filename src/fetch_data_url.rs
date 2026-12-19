//! Bounded, local data: URL decoding for Fetch. No network or document load.

const MAX_URL: usize = 8 * 1024 * 1024;
const MAX_BODY: usize = 8 * 1024 * 1024;

pub(crate) struct Parsed {
    pub url: String,
    pub content_type: String,
    pub body: Vec<u8>,
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn digit(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn decode_base64(input: &[u8]) -> Result<Vec<u8>, String> {
    let mut clean = Vec::new();
    clean.try_reserve_exact(input.len()).map_err(|_| "Could not reserve data URL base64 input.")?;
    for &byte in input {
        if matches!(byte, b'\t' | b'\n' | b'\x0c' | b'\r' | b' ') { continue; }
        clean.push(byte);
    }
    let encoded_length = clean.len();
    let mut padding = 0;
    while clean.last() == Some(&b'=') { clean.pop(); padding += 1; }
    if padding > 2 || (padding != 0 && encoded_length % 4 != 0)
        || (padding == 1 && clean.len() % 4 != 3)
        || (padding == 2 && clean.len() % 4 != 2)
    {
        return Err("Invalid data URL base64 padding.".into());
    }
    if clean.len() % 4 == 1 || clean.iter().any(|&byte| digit(byte).is_none()) {
        return Err("Invalid data URL base64 body.".into());
    }
    let length = clean.len().checked_mul(3).ok_or("Data URL body is too large.")? / 4;
    if length > MAX_BODY { return Err("Data URL body exceeds 8 MiB.".into()); }
    let mut output = Vec::new();
    output.try_reserve_exact(length).map_err(|_| "Could not reserve data URL body.")?;
    let mut bits = 0_u32;
    let mut count = 0_u8;
    for byte in clean {
        bits = (bits << 6) | u32::from(digit(byte).unwrap());
        count += 6;
        if count >= 8 {
            count -= 8;
            output.push(((bits >> count) & 0xff) as u8);
        }
    }
    Ok(output)
}

pub(super) fn parse(input: &str) -> Result<Parsed, String> {
    if input.len() > MAX_URL { return Err("Data URL exceeds 8 MiB.".into()); }
    if !input.get(..5).is_some_and(|prefix| prefix.eq_ignore_ascii_case("data:")) {
        return Err("Expected a data URL.".into());
    }
    let url = input.split('#').next().unwrap_or(input);
    let comma = url.find(',').ok_or("Data URL has no comma separator.")?;
    let mut header = url[5..comma].trim_matches(|c: char| c.is_ascii_whitespace());
    if header.len() > 1024 { return Err("Data URL media header exceeds 1 KiB.".into()); }
    let base64 = header.get(header.len().saturating_sub(6)..)
        .is_some_and(|tail| tail.eq_ignore_ascii_case("base64"))
        && header[..header.len().saturating_sub(6)].trim_end_matches(' ').ends_with(';');
    if base64 {
        header = header[..header.len() - 6].trim_end_matches(' ').trim_end_matches(';');
    }
    let media = if header.is_empty() {
        "text/plain;charset=US-ASCII".to_owned()
    } else if header.starts_with(';') {
        format!("text/plain{header}")
    } else {
        header.to_owned()
    };
    let content_type = super::super::mime::parse(&media)
        .map_err(|_| "Invalid data URL media type.")?
        .map(|value| value.serialize())
        .transpose()
        .map_err(|_| "Invalid data URL media type.")?
        .unwrap_or_else(|| "text/plain;charset=US-ASCII".into());
    let source = &url.as_bytes()[comma + 1..];
    let mut body = Vec::new();
    body.try_reserve_exact(source.len().min(MAX_BODY)).map_err(|_| "Could not reserve data URL body.")?;
    let mut index = 0;
    while index < source.len() {
        if body.len() == MAX_BODY { return Err("Data URL body exceeds 8 MiB.".into()); }
        if source[index] == b'%' && index + 2 < source.len() {
            if let (Some(a), Some(b)) = (hex(source[index + 1]), hex(source[index + 2])) {
                body.push(a * 16 + b);
                index += 3;
                continue;
            }
        }
        body.push(source[index]);
        index += 1;
    }
    if base64 { body = decode_base64(&body)?; }
    Ok(Parsed { url: url.to_owned(), content_type, body })
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn bounded_data_url_decoding_keeps_mime_fragment_and_binary_bytes() {
        let plain=parse("data:,a%20b#ignored").unwrap();
        assert_eq!(plain.url,"data:,a%20b");
        assert_eq!(plain.content_type,"text/plain;charset=US-ASCII");
        assert_eq!(plain.body,b"a b");
        let base64=parse("data:application/octet-stream;base64,AP9B%0AQQ==").unwrap();
        assert_eq!(base64.content_type,"application/octet-stream");
        assert_eq!(base64.body,[0,255,65,65]);
        assert!(parse("data:,missing").is_ok());
        assert!(parse("data:invalid").is_err());
        assert!(parse("data:;base64,a===").is_err());
        assert_eq!(parse("data:;charset=UTF-8,%C3%A9").unwrap().body,[0xc3,0xa9]);
    }
}
