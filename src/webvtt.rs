//! WebVTT file and cue parsing, with placement independent of font measurement.
#![allow(dead_code)]
#[path = "webvtt_entities.rs"]
mod entities;
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Error {
    Signature,
    Limit,
    Cancelled,
    Geometry,
}
type Result<T> = std::result::Result<T, Error>;
pub struct Budget<'a> {
    pub bytes: usize,
    pub count: usize,
    pub depth: usize,
    pub work: usize,
    pub stop: &'a dyn Fn() -> bool,
}
impl Budget<'_> {
    fn tick(&mut self) -> Result<()> {
        if (self.stop)() {
            return Err(Error::Cancelled);
        }
        self.work = self.work.checked_sub(1).ok_or(Error::Limit)?;
        Ok(())
    }
    fn add<T>(&mut self, v: &mut Vec<T>, item: T) -> Result<()> {
        self.tick()?;
        if v.len() >= self.count {
            return Err(Error::Limit);
        }
        v.try_reserve(1).map_err(|_| Error::Limit)?;
        v.push(item);
        Ok(())
    }
}
#[derive(Debug, PartialEq, Eq, Clone, Copy, Default)]
pub enum Direction {
    #[default]
    Horizontal,
    Rl,
    Lr,
}
#[derive(Debug, PartialEq, Eq, Clone, Copy, Default)]
pub enum Align {
    Start,
    #[default]
    Center,
    End,
    Left,
    Right,
}
#[derive(Debug, Clone)]
pub struct Settings {
    pub region: Option<usize>,
    pub direction: Direction,
    pub line: Option<f64>,
    pub snap: bool,
    pub line_align: Align,
    pub position: Option<f64>,
    pub position_align: Option<Align>,
    pub size: f64,
    pub align: Align,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            region: None,
            direction: Direction::Horizontal,
            line: None,
            snap: true,
            line_align: Align::Start,
            position: None,
            position_align: None,
            size: 100.,
            align: Align::Center,
        }
    }
}
#[derive(Debug, Clone)]
pub struct Region {
    pub id: String,
    pub width: f64,
    pub lines: usize,
    pub anchor: [f64; 2],
    pub viewport: [f64; 2],
    pub scroll: bool,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Kind {
    Text(String),
    Time(u64),
    Class,
    Italic,
    Bold,
    Underline,
    Ruby,
    RubyText,
    Voice,
    Language,
}
#[derive(Debug)]
pub struct Node {
    pub parent: Option<usize>,
    pub kind: Kind,
    pub classes: Vec<String>,
    pub annotation: String,
}
#[derive(Debug)]
pub struct Cue {
    pub id: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub settings: Settings,
    pub raw: String,
    pub nodes: Vec<Node>,
}
#[derive(Default, Debug)]
pub struct Track {
    pub regions: Vec<Region>,
    pub styles: Vec<String>,
    pub notes: Vec<String>,
    pub cues: Vec<Cue>,
}
fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|x| x.is_ascii_digit())
}
fn number(s: &str, negative: bool) -> Option<f64> {
    let v = if negative {
        s.strip_prefix('-').unwrap_or(s)
    } else {
        s
    };
    if let Some((a, c)) = v.split_once('.') {
        if !digits(a) || !digits(c) {
            return None;
        }
    } else if !digits(v) {
        return None;
    }
    s.parse::<f64>().ok().filter(|x| x.is_finite())
}
fn percent(s: &str) -> Option<f64> {
    number(s.strip_suffix('%')?, false).filter(|x| *x <= 100.)
}
fn pair(s: &str) -> Option<[f64; 2]> {
    let (a, b) = s.split_once(',')?;
    Some([percent(a)?, percent(b)?])
}
fn region(s: &str, b: &mut Budget<'_>) -> Result<Region> {
    let mut r = Region {
        id: String::new(),
        width: 100.,
        lines: 3,
        anchor: [0., 100.],
        viewport: [0., 100.],
        scroll: false,
    };
    for t in s.split_ascii_whitespace() {
        b.tick()?;
        let Some((key, value)) = t.split_once(':') else {
            continue;
        };
        match key {
            "id" if !value.is_empty() && !value.contains("-->") => r.id = value.into(),
            "width" => r.width = percent(value).unwrap_or(r.width),
            "lines" if digits(value) => r.lines = value.parse().unwrap_or(r.lines),
            "regionanchor" => r.anchor = pair(value).unwrap_or(r.anchor),
            "viewportanchor" => r.viewport = pair(value).unwrap_or(r.viewport),
            "scroll" if value == "up" => r.scroll = true,
            _ => (),
        }
    }
    Ok(r)
}
fn settings(s: &str, regions: &[Region], b: &mut Budget<'_>) -> Result<Settings> {
    let mut c = Settings::default();
    for t in s.split_ascii_whitespace() {
        b.tick()?;
        let Some((k, v)) = t.split_once(':') else {
            continue;
        };
        if v.is_empty() {
            continue;
        }
        let (p, a) = v.split_once(',').map_or((v, None), |(p, a)| (p, Some(a)));
        match k {
            "region" => {
                c.region = None;
                for (i, r) in regions.iter().enumerate().rev() {
                    b.tick()?;
                    if r.id == v {
                        c.region = Some(i);
                        break;
                    }
                }
            }
            "vertical" => {
                c.direction = match v {
                    "lr" => Direction::Lr,
                    "rl" => Direction::Rl,
                    _ => continue,
                };
                c.region = None
            }
            "line" => {
                let snap = !p.ends_with('%');
                let line = if snap { number(p, true) } else { percent(p) };
                if line.is_none() {
                    continue;
                }
                c.line_align = match a {
                    Some("start") => Align::Start,
                    Some("center") => Align::Center,
                    Some("end") => Align::End,
                    None => c.line_align,
                    _ => continue,
                };
                c.line = line;
                c.snap = snap;
                c.region = None
            }
            "position" => {
                let Some(pos) = percent(p) else { continue };
                c.position_align = match a {
                    Some("line-left") => Some(Align::Left),
                    Some("line-right") => Some(Align::Right),
                    Some("center") => Some(Align::Center),
                    None => c.position_align,
                    _ => continue,
                };
                c.position = Some(pos)
            }
            "size" => {
                if let Some(size) = percent(v) {
                    c.size = size;
                    if size != 100. {
                        c.region = None
                    }
                }
            }
            "align" => {
                c.align = match v {
                    "left" => Align::Left,
                    "right" => Align::Right,
                    "start" => Align::Start,
                    "center" => Align::Center,
                    "end" => Align::End,
                    _ => continue,
                }
            }
            _ => (),
        }
    }
    Ok(c)
}
fn two(s: &str) -> Option<(u64, &str)> {
    let v = s.get(..2)?;
    if !digits(v) {
        return None;
    }
    Some((v.parse().ok()?, s.get(2..)?))
}
fn timestamp(s: &str) -> Option<(u64, &str)> {
    let (part, s) = s.split_once(':')?;
    if !digits(part) {
        return None;
    }
    let first = part.parse::<u64>().ok()?;
    let (second, tail) = two(s)?;
    let (h, m, sec, tail) = if part.len() != 2 || first > 59 || tail.starts_with(':') {
        let (sec, tail) = two(tail.strip_prefix(':')?)?;
        (first, second, sec, tail)
    } else {
        (0, first, second, tail)
    };
    if m > 59 || sec > 59 {
        return None;
    }
    let tail = tail.strip_prefix('.')?;
    let ms = tail.get(..3)?;
    if !digits(ms) {
        return None;
    }
    Some((
        h.checked_mul(3600000)?
            .checked_add(m * 60000 + sec * 1000 + ms.parse::<u64>().ok()?)?,
        tail.get(3..)?,
    ))
}
fn times(s: &str) -> Option<(u64, u64, &str)> {
    let (start, s) = timestamp(s.trim_ascii_start())?;
    let (end, settings) = timestamp(s.trim_ascii_start().strip_prefix("-->")?.trim_ascii_start())?;
    Some((start, end, settings))
}
fn decode(s: &str, b: &mut Budget<'_>) -> Result<String> {
    let mut input = s;
    let mut result = String::new();
    while let Some((prefix, rest)) = input.split_once('&') {
        b.tick()?;
        result.push_str(prefix);
        input = rest;
        if let Some(num) = rest.strip_prefix('#') {
            let (hex, num) = match num.strip_prefix(['x', 'X']) {
                Some(x) => (true, x),
                None => (false, num),
            };
            let radix = if hex { 16 } else { 10 };
            let mut code = 0u32;
            let mut count = 0;
            for c in num.chars() {
                b.tick()?;
                let Some(d) = c.to_digit(radix) else { break };
                code = code.saturating_mul(radix).saturating_add(d);
                count += 1
            }
            if count > 0 {
                input = &num[count..];
                input = input.strip_prefix(';').unwrap_or(input);
                const C1: [u32; 32] = [
                    8364, 129, 8218, 402, 8222, 8230, 8224, 8225, 710, 8240, 352, 8249, 338, 141,
                    381, 143, 144, 8216, 8217, 8220, 8221, 8226, 8211, 8212, 732, 8482, 353, 8250,
                    339, 157, 382, 376,
                ];
                if (128..160).contains(&code) {
                    code = C1[(code - 128) as usize]
                }
                result.push(if code == 0 {
                    '�'
                } else {
                    char::from_u32(code).unwrap_or('�')
                });
                continue;
            }
        }
        let mut hit = false;
        for n in (1..=rest.len().min(32)).rev() {
            let Some(name) = rest.get(..n) else { continue };
            if let Ok(i) = entities::NAMES.binary_search_by_key(&name, |p| p.0) {
                result.push_str(entities::NAMES[i].1);
                input = &rest[n..];
                hit = true;
                break;
            }
        }
        if !hit {
            result.push('&')
        }
    }
    result.push_str(input);
    Ok(result)
}
pub fn cue_text(mut input: &str, b: &mut Budget<'_>) -> Result<Vec<Node>> {
    if input.len() > b.bytes {
        return Err(Error::Limit);
    }
    let mut nodes = Vec::<Node>::new();
    let mut stack: Vec<(usize, &str)> = vec![];
    while !input.is_empty() {
        b.tick()?;
        let mut parent = stack.last().map(|x| x.0);
        let mut classes = vec![];
        let mut annotation = String::new();
        let mut tag = None;
        let kind = if let Some(rest) = input.strip_prefix('<') {
            let (token, tail) = rest.split_once('>').unwrap_or((rest, ""));
            input = tail;
            if let Some(close) = token.strip_prefix('/') {
                if close == "ruby" && stack.last().is_some_and(|x| x.1 == "rt") {
                    stack.pop();
                }
                if stack.last().is_some_and(|x| x.1 == close) {
                    stack.pop();
                }
                continue;
            }
            if token.as_bytes().first().is_some_and(u8::is_ascii_digit) {
                if let Some((v, "")) = timestamp(token) {
                    Kind::Time(v)
                } else {
                    continue;
                }
            } else {
                let (name, attr) = token
                    .split_once(|c: char| c.is_ascii_whitespace())
                    .unwrap_or((token, ""));
                let mut list = name.split('.');
                let key = list.next().unwrap_or("");
                let kind = match key {
                    "c" => Kind::Class,
                    "b" => Kind::Bold,
                    "u" => Kind::Underline,
                    "i" => Kind::Italic,
                    "v" => Kind::Voice,
                    "lang" => Kind::Language,
                    "ruby" => Kind::Ruby,
                    "rt" if stack.last().is_some_and(|v| v.1 == "ruby") => Kind::RubyText,
                    _ => continue,
                };
                for class in list {
                    b.add(&mut classes, class.to_owned())?
                }
                if matches!(kind, Kind::Language | Kind::Voice) {
                    let raw = decode(attr, b)?;
                    for word in raw.split_ascii_whitespace() {
                        b.tick()?;
                        if !annotation.is_empty() {
                            annotation.push(' ')
                        }
                        annotation.push_str(word)
                    }
                }
                tag = Some(key);
                kind
            }
        } else {
            let n = input.find('<').unwrap_or(input.len());
            let t = decode(&input[..n], b)?;
            input = &input[n..];
            Kind::Text(t)
        };
        if let Some(key) = tag {
            if stack.len() >= b.depth {
                return Err(Error::Limit);
            }
            stack.push((nodes.len(), key))
        }
        b.add(
            &mut nodes,
            Node {
                parent: parent.take(),
                kind,
                classes,
                annotation,
            },
        )?
    }
    Ok(nodes)
}
pub fn parse(bytes: &[u8], b: &mut Budget<'_>) -> Result<Track> {
    b.tick()?;
    if bytes.len() > b.bytes {
        return Err(Error::Limit);
    }
    let text = String::from_utf8_lossy(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes))
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\0', "�");
    let mut lines = vec![];
    for s in text.split('\n') {
        b.add(&mut lines, s)?
    }
    let tail = lines
        .first()
        .and_then(|s| s.strip_prefix("WEBVTT"))
        .ok_or(Error::Signature)?;
    if !tail.is_empty() && !tail.starts_with([' ', '\t']) {
        return Err(Error::Signature);
    }
    let mut i = 1;
    let mut out = Track::default();
    while i < lines.len() && !lines[i].is_empty() && !lines[i].contains("-->") {
        b.tick()?;
        i += 1
    }
    while i < lines.len() {
        b.tick()?;
        if lines[i].is_empty() {
            i += 1;
            continue;
        }
        let start = i;
        let first = lines[i];
        i += 1;
        let timing = if first.contains("-->") {
            Some((first, ""))
        } else if lines.get(i).is_some_and(|line| line.contains("-->")) {
            i += 1;
            Some((lines[i - 1], first))
        } else {
            None
        };
        let text_start = i;
        while i < lines.len() && !lines[i].is_empty() && !lines[i].contains("-->") {
            b.tick()?;
            i += 1
        }
        let raw = lines[text_start..i].join("\n");
        if let Some((t, id)) = timing {
            if let Some((start_ms, end_ms, options)) = times(t) {
                let settings = settings(options, &out.regions, b)?;
                let nodes = cue_text(&raw, b)?;
                b.add(
                    &mut out.cues,
                    Cue {
                        id: id.into(),
                        start_ms,
                        end_ms,
                        settings,
                        raw,
                        nodes,
                    },
                )?
            }
        } else if first == "NOTE" || first.starts_with("NOTE ") || first.starts_with("NOTE\t") {
            b.add(&mut out.notes, lines[start..i].join("\n"))?
        } else if out.cues.is_empty() && i > text_start {
            match first.trim_ascii_end() {
                "STYLE" => b.add(&mut out.styles, raw)?,
                "REGION" => {
                    let r = region(&raw, b)?;
                    b.add(&mut out.regions, r)?
                }
                _ => (),
            }
        }
    }
    Ok(out)
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
impl Rect {
    fn valid(self) -> bool {
        [
            self.x,
            self.y,
            self.w,
            self.h,
            self.x + self.w,
            self.y + self.h,
        ]
        .iter()
        .all(|v| v.is_finite())
            && self.w >= 0.
            && self.h >= 0.
    }
    fn fits(self, v: Rect, avoid: &[Rect], b: &mut Budget<'_>) -> Result<bool> {
        if self.x < v.x
            || self.y < v.y
            || self.x + self.w > v.x + v.w
            || self.y + self.h > v.y + v.h
        {
            return Ok(false);
        }
        for r in avoid {
            b.tick()?;
            if self.x < r.x + r.w
                && self.x + self.w > r.x
                && self.y < r.y + r.h
                && self.y + self.h > r.y
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
pub fn region_box(region: &Region, v: Rect, line: f64) -> Result<Rect> {
    if !v.valid() || line < 0. || !line.is_finite() {
        return Err(Error::Geometry);
    }
    let w = v.w * region.width / 100.;
    let h = line * region.lines as f64;
    let box_ = Rect {
        x: v.x + (v.w * region.viewport[0] - w * region.anchor[0]) / 100.,
        y: v.y + (v.h * region.viewport[1] - h * region.anchor[1]) / 100.,
        w,
        h,
    };
    if box_.valid() {
        Ok(box_)
    } else {
        Err(Error::Geometry)
    }
}
pub struct Measurement {
    pub first: f64,
    pub extent: f64,
    pub rtl: bool,
    pub preceding_tracks: u32,
}
fn closest(rect: Rect, v: Rect, avoid: &[Rect], b: &mut Budget<'_>) -> Result<Rect> {
    if rect.w > v.w || rect.h > v.h {
        return Ok(rect);
    }
    let mut xs = vec![rect.x, v.x, v.x + v.w - rect.w];
    let mut ys = vec![rect.y, v.y, v.y + v.h - rect.h];
    for a in avoid {
        b.add(&mut xs, a.x - rect.w)?;
        b.add(&mut xs, a.x + a.w)?;
        b.add(&mut ys, a.y - rect.h)?;
        b.add(&mut ys, a.y + a.h)?
    }
    let mut best = None;
    let mut result = rect;
    for &x in &xs {
        for &y in &ys {
            b.tick()?;
            let trial = Rect { x, y, ..rect };
            if !trial.valid() || !trial.fits(v, avoid, b)? {
                continue;
            }
            let score = ((x - rect.x).hypot(y - rect.y), y, x);
            if best.is_none_or(|s| score < s) {
                result = trial;
                best = Some(score)
            }
        }
    }
    Ok(result)
}
/// Use a region rectangle as the viewport for cues laid out inside a region.
pub fn place(
    s: &Settings,
    v: Rect,
    m: Measurement,
    avoid: &[Rect],
    b: &mut Budget<'_>,
) -> Result<Option<Rect>> {
    b.tick()?;
    if !v.valid()
        || !m.extent.is_finite()
        || m.extent < 0.
        || !m.first.is_finite()
        || m.first < 0.
        || !(0.0..=100.).contains(&s.size)
    {
        return Err(Error::Geometry);
    }
    for r in avoid {
        b.tick()?;
        if !r.valid() {
            return Err(Error::Geometry);
        }
    }
    let vertical = s.direction != Direction::Horizontal;
    let rl = s.direction == Direction::Rl;
    let (inline, cross) = if vertical { (v.h, v.w) } else { (v.w, v.h) };
    let p = s.position.unwrap_or(match s.align {
        Align::Left => 0.,
        Align::Right => 100.,
        _ => 50.,
    });
    if !(0.0..=100.).contains(&p) {
        return Err(Error::Geometry);
    }
    let resolve = |a| match a {
        Align::Start if m.rtl => Align::Right,
        Align::End if !m.rtl => Align::Right,
        Align::Start | Align::End => Align::Left,
        x => x,
    };
    let anchor = resolve(s.position_align.unwrap_or(s.align));
    let (max, ratio) = match anchor {
        Align::Left => (100. - p, 0.),
        Align::Right => (p, 1.),
        _ => (2. * p.min(100. - p), 0.5),
    };
    let length = inline * (s.size.min(max) / 100.);
    let offset = inline * (p / 100.) - length * ratio;
    let bounds = |z: f64| {
        if vertical {
            Rect {
                x: v.x + z,
                y: v.y + offset,
                w: m.extent,
                h: length,
            }
        } else {
            Rect {
                x: v.x + offset,
                y: v.y + z,
                w: length,
                h: m.extent,
            }
        }
    };
    let line = s.line.unwrap_or(if s.snap {
        -1. - m.preceding_tracks as f64
    } else {
        100.
    });
    if !line.is_finite() {
        return Err(Error::Geometry);
    }
    if !s.snap {
        let anchor = match s.line_align {
            Align::End => 1.,
            Align::Center => 0.5,
            _ => 0.,
        };
        let at = cross * (line / 100.) - anchor * m.extent;
        let rect = bounds(at);
        if !rect.valid() {
            return Err(Error::Geometry);
        }
        return Ok(Some(closest(rect, v, avoid, b)?));
    }
    let mut n = (line + 0.5).floor();
    if rl {
        n = -(n + 1.)
    }
    let initial =
        n * m.first + if rl { m.first - m.extent } else { 0. } + if n < 0. { cross } else { 0. };
    if !bounds(initial).valid() {
        return Err(Error::Geometry);
    }
    if m.first == 0. {
        return Ok(Some(bounds(initial)));
    }
    let step = if n < 0. { -m.first } else { m.first };
    for delta in [step, -step] {
        let mut z = initial;
        if z < 0. && delta > 0. {
            z += (-z / delta).ceil() * delta
        }
        if z > cross && delta < 0. {
            z -= ((z - cross) / (-delta)).ceil() * (-delta)
        }
        loop {
            b.tick()?;
            let rect = bounds(z);
            if !rect.valid() {
                return Err(Error::Geometry);
            }
            if rect.fits(v, avoid, b)? {
                return Ok(Some(rect));
            }
            if delta < 0. && z < 0. || delta > 0. && z > cross {
                break;
            }
            let next = z + delta;
            if next == z {
                return Err(Error::Geometry);
            }
            z = next
        }
    }
    Ok(None)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            bytes: 4096,
            count: 128,
            work: 10000,
            depth: 10,
            stop: &|| false,
        }
    }
    #[test]
    fn file_regions_styles_and_recovery() {
        let text="\u{feff}WEBVTT title\r\n\r\nREGION\nid:main width:45% lines:2 regionanchor:0%,100% viewportanchor:10%,90% scroll:up\n\nSTYLE\n::cue { color: lime }\n\nNOTE x\nY\n\nintro\n00:00.000 --> 00:01.200 region:main\nHi\0\n00:01.200 --> 01:02:03.004 line:25%,end position:70%,line-right size:40% align:end vertical:rl\nBye";
        let t = parse(text.as_bytes(), &mut b()).unwrap();
        assert_eq!(t.cues.len(), 2);
        assert_eq!((t.styles.len(), t.notes.len()), (1, 1));
        assert_eq!(t.cues[0].id, "intro");
        assert_eq!(t.cues[0].settings.region, Some(0));
        assert!(t.regions[0].scroll);
        assert_eq!(t.cues[0].raw, "Hi�");
        let c = &t.cues[1];
        assert_eq!(c.end_ms, 3723004);
        assert_eq!(c.settings.direction, Direction::Rl);
        assert_eq!(c.settings.position_align, Some(Align::Right));
        assert_eq!(c.settings.line_align, Align::End);
        assert!(!c.settings.snap)
    }
    #[test]
    fn tree_and_references() {
        let t=cue_text("<v.red A &amp; B><lang en><ruby>x<rt>y</ruby></lang></v><00:01.010>&NotEqualTilde;&#x80;&nbsp;",&mut b()).unwrap();
        assert_eq!(t[0].classes, ["red"]);
        assert_eq!(t[0].annotation, "A & B");
        assert_eq!(t[4].parent, Some(2));
        assert_eq!(t[6].kind, Kind::Time(1010));
        assert_eq!(t[7].kind, Kind::Text("≂\u{338}€\u{a0}".into()));
        assert_eq!(entities::NAMES.len(), 2231)
    }
    fn measure() -> Measurement {
        Measurement {
            first: 10.,
            extent: 10.,
            rtl: false,
            preceding_tracks: 0,
        }
    }
    const V: Rect = Rect {
        x: 10.,
        y: 20.,
        w: 100.,
        h: 60.,
    };
    #[test]
    fn snap_vertical_and_overlap() {
        let mut s = Settings::default();
        let first = place(&s, V, measure(), &[], &mut b()).unwrap().unwrap();
        assert_eq!(first.y, 70.);
        assert_eq!(
            place(&s, V, measure(), &[first], &mut b())
                .unwrap()
                .unwrap()
                .y,
            60.
        );
        s.direction = Direction::Rl;
        s.line = Some(0.);
        assert_eq!(
            place(&s, V, measure(), &[], &mut b()).unwrap().unwrap().x,
            100.
        );
        s.direction = Direction::Lr;
        assert_eq!(
            place(&s, V, measure(), &[], &mut b()).unwrap().unwrap().x,
            10.
        );
        assert!(place(&s, V, measure(), &[V], &mut b()).unwrap().is_none())
    }
    #[test]
    fn percent_nearest_prefers_higher() {
        let s = settings(
            "line:50%,center size:50% position:50%,center",
            &[],
            &mut b(),
        )
        .unwrap();
        let rect = place(&s, V, measure(), &[], &mut b()).unwrap().unwrap();
        assert_eq!((rect.x, rect.y), (35., 45.));
        let second = place(&s, V, measure(), &[rect], &mut b()).unwrap().unwrap();
        assert_eq!(second.y, 35.);
        let r = region("width:50% lines:2", &mut b()).unwrap();
        assert_eq!(
            region_box(&r, V, 10.).unwrap(),
            Rect {
                x: 10.,
                y: 60.,
                w: 50.,
                h: 20.
            }
        )
    }
    #[test]
    fn malformed_inputs_and_limits() {
        for stamp in ["11:60.000", "01:00.00", "99999999999999999999:00:00.000"] {
            assert!(timestamp(stamp).is_none())
        }
        assert!(matches!(parse(b"WEBVTTx", &mut b()), Err(Error::Signature)));
        assert!(matches!(
            cue_text("<b><i>", &mut Budget { depth: 1, ..b() }),
            Err(Error::Limit)
        ));
        assert!(matches!(
            parse(
                b"WEBVTT",
                &mut Budget {
                    stop: &|| true,
                    ..b()
                }
            ),
            Err(Error::Cancelled)
        ));
        assert_eq!(
            place(
                &Settings::default(),
                V,
                Measurement {
                    first: f64::NAN,
                    ..measure()
                },
                &[],
                &mut b()
            ),
            Err(Error::Geometry)
        )
    }
}
