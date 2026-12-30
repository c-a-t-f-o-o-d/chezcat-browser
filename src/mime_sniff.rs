//! Resource-header classification and context-specific sniffing.
#![allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    Browsing,
    Image,
    Media,
    Font,
    Plugin,
    Style,
    Script,
    Track,
    Manifest,
}
#[derive(Clone, Copy, Default)]
pub struct Flags {
    pub nosniff: bool,
    pub apache: bool,
    pub supported: bool,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Limit,
    Cancelled,
}
type Result<T> = std::result::Result<T, Error>;
pub struct Budget<'a> {
    pub work: usize,
    pub cancel: &'a dyn Fn() -> bool,
}
impl Budget<'_> {
    fn step(&mut self) -> Result<()> {
        if (self.cancel)() {
            return Err(Error::Cancelled);
        }
        self.work = self.work.checked_sub(1).ok_or(Error::Limit)?;
        Ok(())
    }
}
const PLAIN: &str = "text/plain";
const BINARY: &str = "application/octet-stream";
pub fn apache(value: &[u8]) -> bool {
    matches!(
        value,
        b"text/plain"
            | b"text/plain; charset=ISO-8859-1"
            | b"text/plain; charset=iso-8859-1"
            | b"text/plain; charset=UTF-8"
    )
}
fn white(c: u8) -> bool {
    matches!(c, 9 | 10 | 12 | 13 | 32)
}
fn trim(x: &[u8]) -> &[u8] {
    &x[x.iter().position(|&c| !white(c)).unwrap_or(x.len())..]
}
fn bom(x: &[u8]) -> bool {
    x.starts_with(b"\xfe\xff") || x.starts_with(b"\xff\xfe") || x.starts_with(b"\xef\xbb\xbf")
}
fn text(x: &[u8]) -> &'static str {
    if x.iter().any(|c| matches!(c,0..=8|11|14..=26|28..=31)) {
        BINARY
    } else {
        PLAIN
    }
}
fn table(x: &[u8], patterns: &[(&[u8], &'static str)]) -> Option<&'static str> {
    patterns
        .iter()
        .find_map(|(p, m)| x.starts_with(p).then_some(*m))
}
fn image(x: &[u8]) -> Option<&'static str> {
    if x.starts_with(b"RIFF") && x.get(8..14) == Some(b"WEBPVP") {
        return Some("image/webp");
    }
    table(
        x,
        &[
            (b"\0\0\x01\0", "image/x-icon"),
            (b"\0\0\x02\0", "image/x-icon"),
            (b"BM", "image/bmp"),
            (b"GIF87a", "image/gif"),
            (b"GIF89a", "image/gif"),
            (b"\x89PNG\r\n\x1a\n", "image/png"),
            (b"\xff\xd8\xff", "image/jpeg"),
        ],
    )
}
fn font(x: &[u8]) -> Option<&'static str> {
    if x.get(34..36) == Some(b"LP") {
        return Some("application/vnd.ms-fontobject");
    }
    table(
        x,
        &[
            (b"\0\x01\0\0", "font/ttf"),
            (b"OTTO", "font/otf"),
            (b"ttcf", "font/collection"),
            (b"wOFF", "font/woff"),
            (b"wOF2", "font/woff2"),
        ],
    )
}
fn archive(x: &[u8]) -> Option<&'static str> {
    table(
        x,
        &[
            (b"\x1f\x8b\x08", "application/x-gzip"),
            (b"PK\x03\x04", "application/zip"),
            (b"Rar!\x1a\x07\0", "application/x-rar-compressed"),
        ],
    )
}
fn mp4(x: &[u8]) -> bool {
    if x.len() < 12 || &x[4..8] != b"ftyp" {
        return false;
    }
    let n = u32::from_be_bytes([x[0], x[1], x[2], x[3]]) as usize;
    n >= 12
        && n <= x.len()
        && n % 4 == 0
        && (&x[8..11] == b"mp4"
            || x.get(16..n)
                .is_some_and(|v| v.chunks_exact(4).any(|c| c.starts_with(b"mp4"))))
}
fn webm(x: &[u8]) -> bool {
    if !x.starts_with(b"\x1aE\xdf\xa3") {
        return false;
    }
    for i in 4..38.min(x.len()) {
        if x.get(i..i + 2) != Some(b"B\x82") {
            continue;
        }
        let Some(&h) = x.get(i + 2) else { return false };
        if h == 0 {
            return false;
        }
        let width = h.leading_zeros() as usize + 1;
        let Some(field) = x.get(i + 2..i + 2 + width) else {
            return false;
        };
        let mut n = usize::from(h & ((255u16 >> width) as u8));
        for &c in &field[1..] {
            let Some(z) = n.checked_mul(256).and_then(|v| v.checked_add(c.into())) else {
                return false;
            };
            n = z
        }
        let Some(v) = x[i + 2 + width..].get(..n) else {
            return false;
        };
        return v
            .strip_suffix(b"webm")
            .is_some_and(|p| p.iter().all(|&x| x == 0));
    }
    false
}
fn frame(x: &[u8]) -> Option<usize> {
    if x.len() < 4 || x[0] != 255 || x[1] & 0xe6 != 0xe2 {
        return None;
    }
    let version = x[1] >> 3 & 3;
    let rate = (x[2] >> 4) as usize;
    let sample = ((x[2] >> 2) & 3) as usize;
    if version == 1 || rate == 0 || rate == 15 || sample == 3 {
        return None;
    }
    let freq = [44100usize, 48000, 32000][sample] / [4, 1, 2, 1][version as usize];
    let kbps = if version == 3 {
        [
            0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
        ]
    } else {
        [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160]
    }[rate];
    Some(kbps * if version == 3 { 144000 } else { 72000 } / freq + usize::from((x[2] >> 1) & 1))
}
fn media(x: &[u8]) -> Option<&'static str> {
    if x.starts_with(b"FORM") && x.get(8..12) == Some(b"AIFF") {
        return Some("audio/aiff");
    }
    if x.starts_with(b"RIFF") {
        match x.get(8..12) {
            Some(b"AVI ") => return Some("video/avi"),
            Some(b"WAVE") => return Some("audio/wave"),
            _ => {}
        }
    }
    if let Some(t) = table(
        x,
        &[
            (b"ID3", "audio/mpeg"),
            (b"OggS\0", "application/ogg"),
            (b"MThd\0\0\0\x06", "audio/midi"),
        ],
    ) {
        return Some(t);
    }
    if mp4(x) {
        Some("video/mp4")
    } else if webm(x) {
        Some("video/webm")
    } else if frame(x).and_then(|n| x.get(n..)).and_then(frame).is_some() {
        Some("audio/mpeg")
    } else {
        None
    }
}
fn scriptable(x: &[u8]) -> Option<&'static str> {
    let s = trim(x);
    for t in [
        "<!DOCTYPE HTML",
        "<HTML",
        "<HEAD",
        "<SCRIPT",
        "<IFRAME",
        "<H1",
        "<DIV",
        "<FONT",
        "<TABLE",
        "<A",
        "<STYLE",
        "<TITLE",
        "<B",
        "<BODY",
        "<BR",
        "<P",
        "<!--",
    ] {
        if s.get(..t.len())
            .is_some_and(|v| v.eq_ignore_ascii_case(t.as_bytes()))
            && matches!(s.get(t.len()), Some(b' ' | b'>'))
        {
            return Some("text/html");
        }
    }
    if s.starts_with(b"<?xml") {
        Some("text/xml")
    } else if x.starts_with(b"%PDF-") {
        Some("application/pdf")
    } else {
        None
    }
}
fn header<'a>(x: &'a [u8], b: &mut Budget) -> Result<&'a [u8]> {
    b.step()?;
    let x = &x[..x.len().min(1445)];
    for _ in x {
        b.step()?
    }
    Ok(x)
}
/// Legacy feed identification is separate from preservation of supplied HTML.
pub fn feed(x: &[u8], b: &mut Budget) -> Result<Option<&'static str>> {
    let v = header(x, b)?;
    let mut s = v.strip_prefix(b"\xef\xbb\xbf").unwrap_or(v);
    loop {
        b.step()?;
        s = trim(s);
        let stop: &[u8] = if s.starts_with(b"<!--") {
            b"-->"
        } else if s.starts_with(b"<?") {
            b"?>"
        } else if s.starts_with(b"<!") {
            b">"
        } else {
            break;
        };
        let Some(i) = s.windows(stop.len()).position(|p| p == stop) else {
            return Ok(None);
        };
        s = &s[i + stop.len()..]
    }
    let has = |v: &[u8]| s.windows(v.len()).any(|x| x == v);
    Ok(
        if s.starts_with(b"<rss")
            || s.starts_with(b"<rdf:RDF")
                && has(b"http://www.w3.org/1999/02/22-rdf-syntax-ns#")
                && has(b"http://purl.org/rss/1.0/")
        {
            Some("application/rss+xml")
        } else if s.starts_with(b"<feed") {
            Some("application/atom+xml")
        } else {
            None
        },
    )
}
/// The caller supplies the parsed MIME essence and whether it supports that type.
pub fn sniff(
    data: &[u8],
    supplied: Option<&str>,
    context: Context,
    flags: Flags,
    b: &mut Budget,
) -> Result<Option<String>> {
    let x = header(data, b)?;
    if let Some(s) = supplied {
        for _ in s.bytes() {
            b.step()?
        }
    }
    let known = supplied.map(str::to_ascii_lowercase);
    let t = known.as_deref().unwrap_or("");
    let xml = matches!(t, "application/xml" | "text/xml") || t.ends_with("+xml");
    let m = match context {
        Context::Track => Some("text/vtt"),
        Context::Manifest => Some("text/cache-manifest"),
        Context::Plugin if supplied.is_none() => Some(BINARY),
        _ if xml => None,
        Context::Image => image(x),
        Context::Media => media(x),
        Context::Font => font(x),
        Context::Browsing
            if supplied.is_none()
                || matches!(t, "unknown/unknown" | "application/unknown" | "*/*") =>
        {
            let script = if flags.nosniff { None } else { scriptable(x) };
            script
                .or_else(|| {
                    if x.starts_with(b"%!PS-Adobe-") {
                        Some("application/postscript")
                    } else if x.len() >= 4 && bom(x) {
                        Some(PLAIN)
                    } else {
                        None
                    }
                })
                .or_else(|| image(x))
                .or_else(|| media(x))
                .or_else(|| archive(x))
                .or_else(|| Some(text(x)))
        }
        Context::Browsing if flags.nosniff || t == "text/html" => None,
        Context::Browsing if flags.apache => Some(if bom(x) { PLAIN } else { text(x) }),
        Context::Browsing if flags.supported && t.starts_with("image/") => image(x),
        Context::Browsing
            if flags.supported
                && (t.starts_with("audio/")
                    || t.starts_with("video/")
                    || t == "application/ogg") =>
        {
            media(x)
        }
        _ => None,
    };
    Ok(m.map(str::to_owned).or(known))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            work: 5000,
            cancel: &|| false,
        }
    }
    fn unknown(x: &[u8]) -> String {
        sniff(x, None, Context::Browsing, Flags::default(), &mut b())
            .unwrap()
            .unwrap()
    }
    #[test]
    fn signatures() {
        for (v, t) in [
            (b"GIF87a".as_slice(), "image/gif"),
            (b"RIFF1234WEBPVP", "image/webp"),
            (b"\xff\xd8\xff", "image/jpeg"),
            (b"FORM0000AIFF", "audio/aiff"),
            (b"OggS\0", "application/ogg"),
            (b"MThd\0\0\0\x06", "audio/midi"),
            (b"RIFFxxxxWAVE", "audio/wave"),
            (b"PK\x03\x04", "application/zip"),
            (b"%!PS-Adobe-", "application/postscript"),
            (b"\x1b", PLAIN),
            (b"\x0b", BINARY),
        ] {
            assert_eq!(unknown(v), t)
        }
    }
    #[test]
    fn media_algorithms() {
        assert!(mp4(b"\0\0\0\x14ftypisom0000mp42"));
        assert!(!mp4(b"\0\0\0\x10ftypisommp42"));
        assert!(webm(b"\x1aE\xdf\xa3\x80B\x82\x85\0webm"));
        assert!(!webm(b"\x1aE\xdf\xa3B\x82\x01\0\0\0\0\0\0\x01x"));
        let mut v = vec![0; 421];
        for i in [0, 417] {
            v[i..i + 4].copy_from_slice(&[255, 251, 144, 0])
        }
        assert_eq!(unknown(&v), "audio/mpeg");
        assert_ne!(unknown(&v[..420]), "audio/mpeg")
    }
    #[test]
    fn html_flags_and_feeds() {
        assert_eq!(unknown(b"\r\n<dIv class=x>"), "text/html");
        for s in ["<div/", "<div\t", "<bodyguard>", " %PDF-"] {
            assert_eq!(unknown(s.as_bytes()), PLAIN)
        }
        assert_eq!(
            sniff(
                b"<div>",
                None,
                Context::Browsing,
                Flags {
                    nosniff: true,
                    ..Default::default()
                },
                &mut b()
            )
            .unwrap()
            .unwrap(),
            PLAIN
        );
        assert_eq!(
            feed(b"\xef\xbb\xbf <?xml?> <!-- x --> <feed>", &mut b()),
            Ok(Some("application/atom+xml"))
        );
        assert!(apache(b"text/plain; charset=UTF-8"));
        assert!(!apache(b"text/plain;charset=UTF-8"))
    }
    #[test]
    fn contexts_and_limits() {
        for (c, t) in [
            (Context::Font, "font/woff2"),
            (Context::Track, "text/vtt"),
            (Context::Manifest, "text/cache-manifest"),
            (Context::Plugin, BINARY),
        ] {
            assert_eq!(
                sniff(b"wOF2", None, c, Flags::default(), &mut b())
                    .unwrap()
                    .unwrap(),
                t
            )
        }
        assert_eq!(
            sniff(
                b"GIF89a",
                Some("image/svg+xml"),
                Context::Image,
                Flags::default(),
                &mut b()
            )
            .unwrap()
            .unwrap(),
            "image/svg+xml"
        );
        assert_eq!(
            sniff(
                b"\0",
                Some(PLAIN),
                Context::Browsing,
                Flags {
                    apache: true,
                    ..Default::default()
                },
                &mut b()
            )
            .unwrap()
            .unwrap(),
            BINARY
        );
        assert_eq!(
            feed(b"x", &mut Budget { work: 0, ..b() }),
            Err(Error::Limit)
        );
        assert_eq!(
            feed(
                b"x",
                &mut Budget {
                    cancel: &|| true,
                    ..b()
                }
            ),
            Err(Error::Cancelled)
        )
    }
}
