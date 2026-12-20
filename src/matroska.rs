//! Original finite local Matroska slice and bounded WebM initialization reader.
//! Codec decoding remains restricted to the independently implemented paths.
use crate::{audio, media};
use std::{ops::Range, sync::Arc, time::Duration};
pub struct Asset {
    pub video: media::Asset,
    pub audio: Arc<audio::Clip>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WebmCodec { Vp9, Opus }

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct WebmTrack {
    pub number: u64,
    pub uid: u64,
    pub codec: WebmCodec,
    pub dimensions: Option<(u32,u32)>,
    pub channels: Option<u16>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct WebmInit {
    pub timecode_scale: u64,
    pub tracks: Vec<WebmTrack>,
    pub consumed: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct WebmPacket {
    pub track: u64,
    pub presentation: Duration,
    pub keyframe: bool,
    pub body: Range<usize>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct WebmCluster {
    pub packets: Vec<WebmPacket>,
}
struct Element {
    id: u64,
    body: Range<usize>,
}
struct Reader<'a> {
    data: &'a [u8],
    check: &'a dyn Fn() -> Result<(), String>,
}
fn vint(data: &[u8], at: &mut usize, id: bool) -> Result<u64, String> {
    let first = *data.get(*at).ok_or("Truncated EBML variable integer.")?;
    let n = first.leading_zeros() as usize + 1;
    if n > if id { 4 } else { 8 } {
        return Err("Invalid EBML integer width.".into());
    }
    let mut value = u64::from(if id {
        first
    } else {
        first & ((1u8 << (8 - n)) - 1)
    });
    for byte in data
        .get(*at + 1..at.checked_add(n).ok_or("EBML offset overflow.")?)
        .ok_or("Truncated EBML integer.")?
    {
        value = (value << 8) | u64::from(*byte);
    }
    *at += n;
    if !id && value == (1u64 << (7 * n)) - 1 {
        return Err("Unknown-sized EBML elements/track integers are unsupported.".into());
    }
    Ok(value)
}
impl Reader<'_> {
    fn next(&mut self, at: &mut usize, end: usize) -> Result<Option<Element>, String> {
        (self.check)()?;
        if *at == end {
            return Ok(None);
        }
        if *at > end || end > self.data.len() {
            return Err("Matroska element boundary exceeded.".into());
        }
        // Each finite element advances over checked ID/size bytes and its
        // payload. The fixed-depth passes below read a header at most twice;
        // ignored Void records retain no per-element allocation.
        let parent = &self.data[..end];
        let id = vint(parent, at, true)?;
        let len = usize::try_from(vint(parent, at, false)?)
            .map_err(|_| "EBML element length exceeds this machine.")?;
        let finish = at
            .checked_add(len)
            .filter(|&n| n <= end)
            .ok_or("EBML child exceeds its parent.")?;
        let body = *at..finish;
        *at = finish;
        if id == 0xbf {
            return Err("Matroska CRC elements are not implemented in this slice.".into());
        }
        Ok(Some(Element { id, body }))
    }
    fn uint(&self, e: &Element) -> Result<u64, String> {
        let bytes = &self.data[e.body.clone()];
        if bytes.len() > 8 {
            return Err("Matroska integer exceeds 64 bits.".into());
        }
        Ok(bytes
            .iter()
            .fold(0, |value, &b| (value << 8) | u64::from(b)))
    }
    fn float(&self, e: &Element) -> Result<f64, String> {
        let b = &self.data[e.body.clone()];
        let n = match b.len() {
            4 => f32::from_be_bytes(b.try_into().unwrap()) as f64,
            8 => f64::from_be_bytes(b.try_into().unwrap()),
            _ => return Err("Unsupported Matroska float width.".into()),
        };
        if !n.is_finite() {
            return Err("Nonfinite Matroska float.".into());
        }
        Ok(n)
    }
}
fn unique<T>(slot: &mut Option<T>, value: T) -> Result<(), String> {
    if slot.replace(value).is_some() {
        Err("Duplicate singleton Matroska element.".into())
    } else {
        Ok(())
    }
}

fn webm_size(data:&[u8],at:&mut usize)->Result<Option<usize>,String> {
    let first=*data.get(*at).ok_or("Truncated WebM element size.")?;
    let width=first.leading_zeros() as usize+1;
    if width>8 {return Err("Invalid WebM element size width.".into())}
    let mut value=u64::from(first & ((1u8 << (8-width))-1));
    let end=at.checked_add(width).filter(|&end|end<=data.len()).ok_or("Truncated WebM element size.")?;
    for &byte in &data[*at+1..end] {value=(value<<8)|u64::from(byte)}
    *at=end;
    if value==(1u64<<(7*width))-1 {return Ok(None)}
    usize::try_from(value).map(Some).map_err(|_|"WebM element size exceeds this machine.".into())
}

fn webm_next(data:&[u8],at:&mut usize,end:usize)->Result<Option<Element>,String> {
    if *at==end {return Ok(None)}
    if *at>end || end>data.len() {return Err("WebM element boundary exceeded.".into())}
    let id=vint(&data[..end],at,true)?;
    let size=webm_size(&data[..end],at)?.ok_or("Unknown size is only supported on the WebM Segment or Cluster.")?;
    let finish=at.checked_add(size).filter(|&finish|finish<=end).ok_or("WebM child exceeds its parent.")?;
    let body=*at..finish;
    *at=finish;
    Ok(Some(Element{id,body}))
}

fn webm_uint(data:&[u8],body:Range<usize>)->Result<u64,String> {
    let bytes=&data[body];
    if bytes.is_empty()||bytes.len()>8 {return Err("Invalid WebM integer width.".into())}
    Ok(bytes.iter().fold(0u64,|value,&byte|(value<<8)|u64::from(byte)))
}

fn webm_track(data:&[u8],range:Range<usize>)->Result<WebmTrack,String> {
    let (mut number,mut uid,mut kind,mut codec)=(None,None,None,None);
    let (mut width,mut height,mut channels)=(None,None,None);
    let mut at=range.start;
    while let Some(e)=webm_next(data,&mut at,range.end)? {
        match e.id {
            0xd7=>unique(&mut number,webm_uint(data,e.body)?)?,
            0x73c5=>unique(&mut uid,webm_uint(data,e.body)?)?,
            0x83=>unique(&mut kind,webm_uint(data,e.body)?)?,
            0x86=>{
                let value=match &data[e.body] {
                    b"V_VP9"=>WebmCodec::Vp9,
                    b"A_OPUS"=>WebmCodec::Opus,
                    _=>return Err("WebM initialization has an unsupported codec ID.".into()),
                };
                unique(&mut codec,value)?;
            }
            0xe0=>{
                let mut pos=e.body.start;
                while let Some(f)=webm_next(data,&mut pos,e.body.end)? {
                    match f.id {
                        0xb0=>unique(&mut width,webm_uint(data,f.body)?)?,
                        0xba=>unique(&mut height,webm_uint(data,f.body)?)?,
                        _=>{},
                    }
                }
            }
            0xe1=>{
                let mut pos=e.body.start;
                while let Some(f)=webm_next(data,&mut pos,e.body.end)? {
                    if f.id==0x9f {unique(&mut channels,webm_uint(data,f.body)?)?}
                }
            }
            _=>{},
        }
    }
    let number=number.filter(|&n|n>0).ok_or("Missing WebM track number.")?;
    let uid=uid.filter(|&n|n>0).ok_or("Missing WebM track UID.")?;
    let codec=codec.ok_or("Missing WebM codec ID.")?;
    let dimensions=if codec==WebmCodec::Vp9 && kind==Some(1) && channels.is_none() {
        let w=u32::try_from(width.ok_or("Missing WebM video width.")?).map_err(|_|"WebM video width overflow.")?;
        let h=u32::try_from(height.ok_or("Missing WebM video height.")?).map_err(|_|"WebM video height overflow.")?;
        if w==0||h==0||w>8192||h>8192 {return Err("WebM video dimensions exceed allowance.".into())}
        Some((w,h))
    } else {None};
    let channels=if codec==WebmCodec::Opus && kind==Some(2) && width.is_none() && height.is_none() {
        let count=u16::try_from(channels.ok_or("Missing WebM Opus channel count.")?).map_err(|_|"WebM channel count overflow.")?;
        if !(1..=8).contains(&count) {return Err("WebM Opus channels exceed allowance.".into())}
        Some(count)
    } else {None};
    if dimensions.is_none()&&channels.is_none() {return Err("WebM track type and codec disagree.".into())}
    Ok(WebmTrack{number,uid,codec,dimensions,channels})
}

/// Inspect only the initialization boundary and offered track identities.
/// This does not admit VP9 or Opus decoding or claim to parse media packets.
pub(crate) fn parse_webm_init(data:&[u8])->Result<WebmInit,String> {
    if data.len()>1024*1024 {return Err("WebM initialization exceeds 1 MiB.".into())}
    let mut at=0;
    let header=webm_next(data,&mut at,data.len())?.filter(|e|e.id==0x1a45dfa3)
        .ok_or("Missing WebM EBML header.")?;
    let mut pos=header.body.start;
    let mut doc_type=None;
    while let Some(e)=webm_next(data,&mut pos,header.body.end)? {
        if e.id==0x4282 {
            unique(&mut doc_type,&data[e.body])?;
        }
    }
    if doc_type!=Some(&b"webm"[..]) {return Err("EBML document is not WebM.".into())}
    if vint(data,&mut at,true)?!=0x18538067 {return Err("Missing WebM Segment header.".into())}
    let segment_start=at;
    let declared=webm_size(data,&mut at)?;
    let end=match declared {
        Some(size)=>{
            let limit=at.checked_add(size).ok_or("WebM Segment size overflow.")?;
            if limit<data.len() {return Err("Trailing data follows the declared WebM Segment.".into())}
            limit.min(data.len())
        },
        None=>data.len(),
    };
    if end<at || at<segment_start {return Err("Invalid WebM Segment boundary.".into())}
    let (mut info,mut tracks)=(false,None);
    let mut scale=1_000_000u64;
    let mut consumed=at;
    while at<end {
        let mut probe=at;
        let id=vint(&data[..end],&mut probe,true)?;
        if id==0x1f43b675 {
            if !info||tracks.is_none() {return Err("WebM Cluster precedes initialization tracks.".into())}
            break;
        }
        if id==0x1a45dfa3 {return Err("New EBML header interrupts WebM initialization.".into())}
        let e=webm_next(data,&mut at,end)?.unwrap();
        match e.id {
            0x1549a966=>{
                if info||tracks.is_some() {return Err("WebM Segment Info is duplicated or out of order.".into())}
                info=true;
                let mut i=e.body.start;
                while let Some(f)=webm_next(data,&mut i,e.body.end)? {
                    if f.id==0x2ad7b1 {scale=webm_uint(data,f.body)?}
                }
            }
            0x1654ae6b=>{
                if !info||tracks.is_some() {return Err("WebM Tracks are duplicated or out of order.".into())}
                let mut i=e.body.start;
                let mut entries=Vec::new();
                while let Some(f)=webm_next(data,&mut i,e.body.end)? {
                    if f.id==0xae {
                        if entries.len()>=2 {return Err("WebM track count exceeds allowance.".into())}
                        entries.push(webm_track(data,f.body)?);
                    }
                }
                if entries.is_empty() {return Err("WebM Tracks are empty.".into())}
                if entries.len()==2 && (entries[0].number==entries[1].number||entries[0].uid==entries[1].uid||entries[0].codec==entries[1].codec) {
                    return Err("WebM track identities or kinds are duplicated.".into())
                }
                tracks=Some(entries);
            }
            _=>{},
        }
        consumed=at;
    }
    if !info||scale==0 {return Err("Missing WebM Segment Info or invalid timecode scale.".into())}
    let tracks=tracks.ok_or("Missing WebM Tracks.")?;
    Ok(WebmInit{timecode_scale:scale,tracks,consumed})
}

/// Read one complete WebM Cluster into packet ranges without decoding codecs.
pub(crate) fn parse_webm_cluster(data:&[u8],init:&WebmInit)->Result<WebmCluster,String> {
    if data.len()>16*1024*1024 {return Err("WebM Cluster exceeds 16 MiB.".into())}
    let mut at=0;
    if vint(data,&mut at,true)?!=0x1f43b675 {return Err("Missing WebM Cluster header.".into())}
    let size=webm_size(data,&mut at)?;
    let end=match size {
        Some(length)=>at.checked_add(length).filter(|&end|end==data.len()).ok_or("WebM Cluster length does not match the media segment.")?,
        None=>data.len(),
    };
    let mut stamp=None;
    let mut last=None;
    let mut packets=Vec::new();
    while let Some(e)=webm_next(data,&mut at,end)? {
        match e.id {
            0xe7=>{
                if !packets.is_empty() {return Err("WebM Cluster Timecode follows a block.".into())}
                unique(&mut stamp,webm_uint(data,e.body)?)?;
            }
            0xa3=>{
                let cluster=stamp.ok_or("WebM Cluster Timecode must precede blocks.")?;
                if packets.len()>=2048 {return Err("WebM Cluster packet count exceeds allowance.".into())}
                let bytes=&data[e.body.clone()];
                let mut offset=0;
                let number=vint(bytes,&mut offset,false)?;
                init.tracks.iter().find(|t|t.number==number)
                    .ok_or("WebM SimpleBlock refers to an unknown track.")?;
                let header=bytes.get(offset..offset+3).ok_or("Truncated WebM SimpleBlock.")?;
                if header[2]&0x7f!=0 {return Err("Laced/invisible/discardable WebM blocks are not implemented in this slice.".into())}
                let relative=i16::from_be_bytes([header[0],header[1]]);
                let ticks=i128::from(cluster)+i128::from(relative);
                let nanos=u64::try_from(ticks).ok().and_then(|ticks|ticks.checked_mul(init.timecode_scale))
                    .ok_or("Negative or overflowing WebM timestamp.")?;
                let presentation=Duration::from_nanos(nanos);
                if last.is_some_and(|prior|presentation<prior) {return Err("WebM Cluster blocks are out of presentation order.".into())}
                last=Some(presentation);
                let body=e.body.start+offset+3..e.body.end;
                if body.is_empty()||body.len()>8*1024*1024 {return Err("WebM packet size exceeds allowance.".into())}
                packets.push(WebmPacket{track:number,presentation,keyframe:header[2]&0x80!=0,body});
            }
            0xec=>{},
            _=>return Err("Unsupported WebM Cluster child in this bounded slice.".into()),
        }
    }
    if stamp.is_none()||packets.is_empty() {
        return Err("WebM Cluster lacks timecode or packets.".into())
    }
    Ok(WebmCluster{packets})
}

const WEBM_INIT_LIMIT: usize = 1024 * 1024;
const WEBM_APPEND_LIMIT: usize = 16 * 1024 * 1024;
const WEBM_CLUSTERS_PER_APPEND: usize = 256;

fn stream_vint(data: &[u8], at: &mut usize, id: bool) -> Result<Option<u64>, String> {
    match vint(data, at, id) {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.starts_with("Truncated ") => Ok(None),
        Err(error) => Err(error),
    }
}

fn stream_size(data: &[u8], at: &mut usize) -> Result<Option<Option<usize>>, String> {
    match webm_size(data, at) {
        Ok(size) => Ok(Some(size)),
        Err(error) if error.starts_with("Truncated ") => Ok(None),
        Err(error) => Err(error),
    }
}

fn stream_element(data: &[u8], start: usize, limit: usize) -> Result<Option<Element>, String> {
    let mut at = start;
    let Some(id) = stream_vint(data, &mut at, true)? else { return Ok(None) };
    let Some(size) = stream_size(data, &mut at)? else { return Ok(None) };
    let size = size.ok_or("Unknown size is only supported on the WebM Segment in incremental input.")?;
    let end = at.checked_add(size).filter(|&end| end <= limit)
        .ok_or("Incremental WebM element exceeds its size allowance.")?;
    if end > data.len() { return Ok(None) }
    Ok(Some(Element { id, body: at..end }))
}

fn stream_init_end(data: &[u8]) -> Result<Option<usize>, String> {
    let Some(header) = stream_element(data, 0, WEBM_INIT_LIMIT)? else { return Ok(None) };
    if header.id != 0x1a45dfa3 { return Err("Missing WebM EBML header.".into()) }
    let mut at = header.body.end;
    let Some(segment) = stream_vint(data, &mut at, true)? else { return Ok(None) };
    if segment != 0x18538067 { return Err("Missing WebM Segment header.".into()) }
    let Some(_) = stream_size(data, &mut at)? else { return Ok(None) };
    loop {
        if at >= WEBM_INIT_LIMIT { return Err("WebM initialization exceeds 1 MiB.".into()) }
        let Some(element) = stream_element(data, at, WEBM_INIT_LIMIT)? else { return Ok(None) };
        if element.id == 0x1f43b675 { return Err("WebM Cluster precedes initialization tracks.".into()) }
        at = element.body.end;
        if element.id == 0x1654ae6b { return Ok(Some(at)) }
    }
}

/// Owns complete cluster bytes so each packet range stays valid after the next append.
/// This is container ingestion only; VP9 and Opus capability probes remain false.
pub(crate) struct WebmIngestCluster {
    pub bytes: Vec<u8>,
    pub cluster: WebmCluster,
}

#[derive(Default)]
pub(crate) struct WebmIngest {
    pending: Vec<u8>,
    init: Option<WebmInit>,
    last_presentation: Option<Duration>,
    failed: bool,
}

impl WebmIngest {
    pub fn initialization(&self) -> Option<&WebmInit> { self.init.as_ref() }

    /// Accept arbitrary byte boundaries while keeping one bounded incomplete unit.
    /// A malformed append retires the stream; callers must create a new owner.
    pub fn append(&mut self, input: &[u8]) -> Result<Vec<WebmIngestCluster>, String> {
        if self.failed { return Err("WebM ingest owner is retired after an invalid append.".into()) }
        let result = self.append_checked(input);
        if result.is_err() {
            self.failed = true;
            self.pending = Vec::new();
            self.init = None;
        }
        result
    }

    fn append_checked(&mut self, input: &[u8]) -> Result<Vec<WebmIngestCluster>, String> {
        let total = self.pending.len().checked_add(input.len())
            .filter(|&total| total <= WEBM_APPEND_LIMIT)
            .ok_or("Incremental WebM append exceeds 16 MiB.")?;
        self.pending.try_reserve_exact(input.len())
            .map_err(|_| "Could not reserve incremental WebM input.")?;
        if self.pending.capacity() > WEBM_APPEND_LIMIT {
            return Err("Incremental WebM backing exceeds 16 MiB.".into());
        }
        self.pending.extend_from_slice(input);
        debug_assert_eq!(self.pending.len(), total);
        if self.init.is_none() {
            let Some(end) = stream_init_end(&self.pending)? else { return Ok(Vec::new()) };
            let init = parse_webm_init(&self.pending[..end])?;
            self.pending.drain(..end);
            self.init = Some(init);
        }
        let mut completed = Vec::new();
        while !self.pending.is_empty() {
            let Some(element) = stream_element(&self.pending, 0, WEBM_APPEND_LIMIT)? else { break };
            if element.id != 0x1f43b675 {
                return Err("Expected a WebM Cluster after initialization.".into());
            }
            if completed.len() >= WEBM_CLUSTERS_PER_APPEND {
                return Err("Too many WebM Clusters in one append.".into());
            }
            let end = element.body.end;
            let cluster = parse_webm_cluster(&self.pending[..end], self.init.as_ref().unwrap())?;
            if self.last_presentation.is_some_and(|last| cluster.packets[0].presentation < last) {
                return Err("WebM Cluster timestamps moved backwards.".into());
            }
            self.last_presentation = cluster.packets.last().map(|packet| packet.presentation);
            let tail = self.pending.split_off(end);
            let bytes = std::mem::replace(&mut self.pending, tail);
            completed.push(WebmIngestCluster { bytes, cluster });
        }
        Ok(completed)
    }
}

#[derive(Default)]
struct Track {
    number: Option<u64>,
    uid: Option<u64>,
    kind: Option<u64>,
    codec: Option<u8>,
    step: Option<u64>,
    width: Option<u64>,
    height: Option<u64>,
    channels: Option<u64>,
    rate: Option<u32>,
    bits: Option<u64>,
}
fn track(r: &mut Reader<'_>, range: Range<usize>) -> Result<Track, String> {
    let mut t = Track::default();
    let mut at = range.start;
    let mut seen = std::collections::HashSet::new();
    while let Some(e) = r.next(&mut at, range.end)? {
        if e.id == 0xec {
            continue;
        }
        if !seen.insert(e.id) {
            return Err("Duplicate Matroska track field.".into());
        }
        match e.id {
            0xd7=>t.number=Some(r.uint(&e)?),0x83=>t.kind=Some(r.uint(&e)?),
            0x86=>t.codec=Some(match &r.data[e.body] {b"V_VP8"=>1,b"A_PCM/INT/LIT"=>2,_=>return Err("Unsupported Matroska codec ID.".into())}),
            0x23e383=>t.step=Some(r.uint(&e)?),
            0xe0|0xe1=>{
                let mut pos=e.body.start;let mut fields=std::collections::HashSet::new();
                while let Some(f)=r.next(&mut pos,e.body.end)? {
                    if f.id==0xec {continue;}if !fields.insert(f.id){return Err("Duplicate Matroska media field.".into());}
                    match (e.id,f.id) {
                        (0xe0,0xb0)=>t.width=Some(r.uint(&f)?),(0xe0,0xba)=>t.height=Some(r.uint(&f)?),
                        (0xe0,0x9a) if matches!(r.uint(&f)?,0|2)=>{},
                        (0xe1,0x9f)=>t.channels=Some(r.uint(&f)?),(0xe1,0x6264)=>t.bits=Some(r.uint(&f)?),
                        (0xe1,0xb5)=>{let rate=r.float(&f)?;if rate<=0.0||rate>u32::MAX as f64||rate.fract()!=0.0{return Err("Muxed PCM requires an integer sample rate.".into());}t.rate=Some(rate as u32);}
                        _=>return Err(format!("Unsupported Matroska video/audio field {:x}.",f.id)),
                    }
                }
            }
            0x73c5=>{let uid=r.uint(&e)?;if uid==0{return Err("Zero Matroska track UID.".into());}t.uid=Some(uid);},
            0xb9 if r.uint(&e)?==1=>{},
            0x88|0x55aa|0x9c if r.uint(&e)?<=1=>{},
            0x23314f if r.float(&e)?==1.0=>{},
            0x56aa|0x56bb if r.uint(&e)?==0=>{},
            _=>return Err(format!("Unsupported Matroska track field {:x}; timing transforms/content encodings are not implemented.",e.id)),
        }
    }
    if t.number.is_none_or(|n| n == 0) || t.codec.is_none() || !seen.contains(&0x73c5) {
        return Err("Missing Matroska track identity.".into());
    }
    // A disabled selected track cannot silently become enabled playback.
    Ok(t)
}
fn append(target: &mut Vec<u8>, bytes: &[u8], limit: usize) -> Result<Range<usize>, String> {
    let start = target.len();
    let end = start
        .checked_add(bytes.len())
        .filter(|&n| n <= limit)
        .ok_or("Demuxed payload byte allowance exceeded.")?;
    target
        .try_reserve(bytes.len())
        .map_err(|_| "Could not grow demuxed payload storage.")?;
    target.extend_from_slice(bytes);
    Ok(start..end)
}
pub fn load(
    data: Vec<u8>,
    vl: media::Limits,
    al: audio::Limits,
    check: &dyn Fn() -> Result<(), String>,
) -> Result<Asset, String> {
    check()?;
    if data.len() > vl.input_bytes.min(al.input_bytes) {
        return Err("Matroska input byte allowance exceeded.".into());
    }
    let mut r = Reader {
        data: &data,
        check,
    };
    let mut at = 0;
    let header = r
        .next(&mut at, data.len())?
        .filter(|e| e.id == 0x1a45dfa3)
        .ok_or("Missing Matroska EBML header.")?;
    let mut p = header.body.start;
    let mut doc = false;
    let mut seen = std::collections::HashSet::new();
    while let Some(e) = r.next(&mut p, header.body.end)? {
        if e.id == 0xec {
            continue;
        }
        if !seen.insert(e.id) {
            return Err("Duplicate EBML header field.".into());
        }
        match e.id {
            0x4282 if &data[e.body.clone()] == b"matroska" => doc = true,
            0x4286 | 0x42f7 if r.uint(&e)? == 1 => {}
            0x42f2 if r.uint(&e)? == 4 => {}
            0x42f3 if r.uint(&e)? == 8 => {}
            0x4287 | 0x4285 if (1..=4).contains(&r.uint(&e)?) => {}
            _ => return Err("Unsupported EBML/Matroska document version or header field.".into()),
        }
    }
    if !doc {
        return Err("This stage requires Matroska, not WebM or another EBML document.".into());
    }
    let segment = r
        .next(&mut at, data.len())?
        .filter(|e| e.id == 0x18538067)
        .ok_or("Missing finite Matroska Segment.")?;
    if at != data.len() {
        return Err("Multiple/trailing Matroska segments are unsupported.".into());
    }
    let (mut scale, mut info, mut tracks, mut declared) = (1_000_000u64, false, None, None);
    let mut pos = segment.body.start;
    // Read track metadata before the second finite pass over Clusters.
    while let Some(e) = r.next(&mut pos, segment.body.end)? {
        match e.id {
            0x1549a966 => {
                if info {
                    return Err("Duplicate Segment Info.".into());
                }
                info = true;
                let mut i = e.body.start;
                let mut seen = std::collections::HashSet::new();
                while let Some(f) = r.next(&mut i, e.body.end)? {
                    if f.id == 0xec {
                        continue;
                    }
                    if !seen.insert(f.id) {
                        return Err("Duplicate Segment Info field.".into());
                    }
                    match f.id {
                        0x2ad7b1 => scale = r.uint(&f)?,
                        0x4489 => declared = Some(r.float(&f)?),
                        0x4d80 | 0x5741 | 0x7ba9 | 0x4461 => {}
                        _ => return Err("Unsupported Segment Info field.".into()),
                    }
                }
            }
            0x1654ae6b => {
                if tracks.is_some() {
                    return Err("Duplicate Tracks.".into());
                }
                let mut ts = Vec::new();
                let mut i = e.body.start;
                while let Some(f) = r.next(&mut i, e.body.end)? {
                    if f.id == 0xec {
                        continue;
                    }
                    if f.id != 0xae || ts.len() >= 2 {
                        return Err("This Matroska slice requires exactly two tracks.".into());
                    }
                    ts.push(track(&mut r, f.body)?);
                }
                tracks = Some(ts);
            }
            0x1f43b675 | 0xec => {}
            _ => return Err(format!("Unsupported Matroska Segment field {:x}.", e.id)),
        }
    }
    if !info || scale == 0 {
        return Err("Missing Segment Info or zero Matroska timestamp scale.".into());
    }
    let tracks = tracks
        .filter(|t| t.len() == 2)
        .ok_or("Exactly one VP8 and one PCM track are required.")?;
    let v = tracks
        .iter()
        .find(|t| t.kind == Some(1) && t.codec == Some(1))
        .ok_or("Missing VP8 video track.")?;
    let a = tracks
        .iter()
        .find(|t| t.kind == Some(2) && t.codec == Some(2))
        .ok_or("Missing little-endian PCM audio track.")?;
    if v.number == a.number || v.uid == a.uid || a.bits != Some(16) {
        return Err("Duplicate track numbers/UIDs or non-PCM16 audio.".into());
    }
    if v.channels.is_some()
        || v.rate.is_some()
        || v.bits.is_some()
        || a.width.is_some()
        || a.height.is_some()
        || a.step.is_some()
    {
        return Err("Track type and audio/video metadata disagree.".into());
    }
    let channels =
        u16::try_from(a.channels.unwrap_or(1)).map_err(|_| "PCM channel count overflow.")?;
    let rate = a.rate.unwrap_or(8000);
    if channels == 0
        || channels > al.channels
        || rate == 0
        || rate > al.sample_rate
        || rate > 1_000_000_000
    {
        return Err("Muxed PCM format allowance exceeded.".into());
    }
    let step = v
        .step
        .filter(|&n| n > 0)
        .ok_or("This video slice requires DefaultDuration.")?;
    let width = usize::try_from(v.width.ok_or("Missing video width.")?)
        .map_err(|_| "Video width overflow.")?;
    let height = usize::try_from(v.height.ok_or("Missing video height.")?)
        .map_err(|_| "Video height overflow.")?;
    let (mut video, mut audio, mut packets, mut audio_frames) =
        (Vec::new(), Vec::new(), Vec::new(), 0u64);
    let mut pos = segment.body.start;
    while let Some(e) = r.next(&mut pos, segment.body.end)? {
        if e.id != 0x1f43b675 {
            continue;
        }
        let mut p = e.body.start;
        let mut stamp = None;
        while let Some(b) = r.next(&mut p, e.body.end)? {
            match b.id {
                0xe7 => unique(&mut stamp, r.uint(&b)?)?,
                0xec => {}
                0xa3 => {
                    let cluster =
                        stamp.ok_or("Cluster Timestamp must precede blocks in this slice.")?;
                    let bytes = &data[b.body];
                    let mut offset = 0;
                    let number = vint(bytes, &mut offset, false)?;
                    let h = bytes
                        .get(offset..offset + 3)
                        .ok_or("Truncated SimpleBlock header.")?;
                    if h[2]&!0x80!=0 {
                        return Err("Only unlaced visible non-discardable SimpleBlocks are implemented.".into());
                    }
                    let ticks = i128::from(cluster) + i128::from(i16::from_be_bytes([h[0], h[1]]));
                    let nanos = u64::try_from(ticks)
                        .ok()
                        .and_then(|t| t.checked_mul(scale))
                        .ok_or("Negative/overflowing Matroska timestamp.")?;
                    let payload = &bytes[offset + 3..];
                    if payload.is_empty() {
                        return Err("Empty Matroska packet.".into());
                    }
                    if Some(number) == v.number {
                        if (h[2]&0x80!=0)!=(payload[0]&1==0) {
                            return Err("Matroska keyframe flag disagrees with the actual VP8 packet.".into());
                        }
                        if packets.len() >= vl.frames || payload.len() > vl.frame_bytes {
                            return Err("Matroska video packet allowance exceeded.".into());
                        }
                        if u64::try_from(packets.len())
                            .ok()
                            .and_then(|n| n.checked_mul(step))
                            != Some(nanos)
                        {
                            return Err("This video slice requires zero-start continuous DefaultDuration timing.".into());
                        }
                        let range = append(&mut video, payload, vl.input_bytes)?;
                        packets
                            .try_reserve(1)
                            .map_err(|_| "Could not grow Matroska video index.")?;
                        packets.push((range, Duration::from_nanos(nanos)));
                    } else if Some(number) == a.number {
                        if h[2]!=0x80 {return Err("PCM SimpleBlocks must remain independent.".into());}
                        let align = usize::from(channels) * 2;
                        if payload.len() % align != 0
                            || u128::from(audio_frames) * 1_000_000_000
                                / u128::from(rate)
                                / u128::from(scale)
                                != u128::from(nanos / scale)
                        {
                            return Err("PCM packets must start at zero with continuous sample timing; gaps/overlaps are unsupported.".into());
                        }
                        audio_frames = audio_frames
                            .checked_add(
                                u64::try_from(payload.len() / align)
                                    .map_err(|_| "PCM packet frame count overflow.")?,
                            )
                            .ok_or("PCM sample count overflow.")?;
                        append(&mut audio, payload, al.input_bytes)?;
                    } else {
                        return Err("SimpleBlock refers to an unknown track.".into());
                    }
                }
                _ => return Err("Unsupported Matroska Cluster field/BlockGroup.".into()),
            }
        }
        if stamp.is_none() {
            return Err("Missing Cluster Timestamp.".into());
        }
    }
    let audio = Arc::new(audio::Clip::from_pcm16(audio, channels, rate, al, check)?);
    let end = u64::try_from(packets.len())
        .ok()
        .and_then(|n| n.checked_mul(step))
        .ok_or("Video end timestamp overflow.")?;
    if audio.duration != Duration::from_nanos(end)
        || declared
            .is_some_and(|d| d <= 0.0 || (d * scale as f64 - end as f64).abs() > scale as f64)
    {
        return Err("Muxed track end/duration mismatch is unsupported.".into());
    }
    let clip = Arc::new(media::Clip::from_packets(
        video,
        packets,
        width,
        height,
        audio.duration,
        vl,
        check,
    )?);
    let initial_index = clip.index_at(Duration::ZERO);
    let first = clip.decode(initial_index, check)?;
    Ok(Asset {
        video: media::Asset {
            clip,
            first,
            initial_index,
        },
        audio,
    })
}

#[cfg(test)]
mod webm_init_tests {
    use super::*;
    fn element(id:&[u8],body:&[u8])->Vec<u8> {
        assert!(body.len()<127);
        let mut bytes=Vec::from(id);
        bytes.push(0x80|body.len() as u8);
        bytes.extend_from_slice(body);
        bytes
    }
    fn entry(number:u8,codec:&[u8],kind:u8)->Vec<u8> {
        let mut body=element(&[0xd7],&[number]);
        body.extend(element(&[0x73,0xc5],&[number]));
        body.extend(element(&[0x83],&[kind]));
        body.extend(element(&[0x86],codec));
        let detail=if kind==1 {
            let mut video=element(&[0xb0],&[64]);video.extend(element(&[0xba],&[48]));
            element(&[0xe0],&video)
        } else {element(&[0xe1],&element(&[0x9f],&[2]))};
        body.extend(detail);
        element(&[0xae],&body)
    }
    fn init()->Vec<u8> {
        let header=element(&[0x1a,0x45,0xdf,0xa3],&element(&[0x42,0x82],b"webm"));
        let info=element(&[0x15,0x49,0xa9,0x66],&element(&[0x2a,0xd7,0xb1],&[0x0f,0x42,0x40]));
        let mut entries=entry(1,b"V_VP9",1);
        entries.extend(entry(2,b"A_OPUS",2));
        let tracks=element(&[0x16,0x54,0xae,0x6b],&entries);
        let mut out=header;
        out.extend_from_slice(&[0x18,0x53,0x80,0x67,0xff]);
        out.extend(info);
        out.extend(element(&[0xec],&[]));
        out.extend(tracks);
        out
    }
    #[test]
    fn webm_init_identifies_bounded_vp9_opus_tracks_before_cluster() {
        let mut bytes=init();
        let length=bytes.len();
        bytes.extend_from_slice(&[0x1f,0x43,0xb6,0x75,0xff]);
        let parsed=parse_webm_init(&bytes).unwrap();
        assert_eq!(parsed.timecode_scale,1_000_000);
        assert_eq!(parsed.consumed,length);
        assert_eq!(parsed.tracks,[WebmTrack{number:1,uid:1,codec:WebmCodec::Vp9,dimensions:Some((64,48)),channels:None},WebmTrack{number:2,uid:2,codec:WebmCodec::Opus,dimensions:None,channels:Some(2)}]);
        assert_eq!(parse_webm_init(&bytes[..length]).unwrap(),parsed);
    }
    #[test]
    fn webm_init_rejects_wrong_document_order_identity_and_bounds() {
        let mut bytes=init();
        let type_at=bytes.windows(4).position(|part|part==b"webm").unwrap();
        bytes[type_at..type_at+4].copy_from_slice(b"test");
        assert!(parse_webm_init(&bytes).is_err());
        let bytes=init();
        for end in [0,1,4,8,bytes.len()-1] {assert!(parse_webm_init(&bytes[..end]).is_err())}
        let mut bytes=init();
        let audio=bytes.windows(6).position(|part|part==b"A_OPUS").unwrap();
        bytes[audio..audio+6].copy_from_slice(b"A_BORK");
        assert!(parse_webm_init(&bytes).is_err());
        let mut bytes=init();
        let cluster=[0x1f,0x43,0xb6,0x75,0xff];
        let segment=bytes.windows(5).position(|part|part==[0x18,0x53,0x80,0x67,0xff]).unwrap()+5;
        bytes.splice(segment..segment,cluster);
        assert!(parse_webm_init(&bytes).is_err());
    }
    fn block(track:u8,millis:i16,flags:u8,payload:&[u8])->Vec<u8> {
        let mut body=vec![0x80|track];
        body.extend_from_slice(&millis.to_be_bytes());
        body.push(flags);
        body.extend_from_slice(payload);
        element(&[0xa3],&body)
    }
    #[test]
    fn webm_cluster_extracts_ordered_vp9_opus_packets_without_decoding() {
        let init=parse_webm_init(&init()).unwrap();
        let mut body=element(&[0xe7],&[0]);
        body.extend(block(1,0,0x80,&[0x12,0x34]));
        body.extend(block(2,1,0x80,&[0x56,0x78]));
        let mut bytes=vec![0x1f,0x43,0xb6,0x75,0xff];
        bytes.extend(body);
        let cluster=parse_webm_cluster(&bytes,&init).unwrap();
        assert_eq!(cluster.packets.len(),2);
        assert_eq!(cluster.packets[0].track,1);
        assert_eq!(cluster.packets[0].presentation,Duration::ZERO);
        assert!(cluster.packets[0].keyframe);
        assert_eq!(&bytes[cluster.packets[0].body.clone()],&[0x12,0x34]);
        assert_eq!(cluster.packets[1].track,2);
        assert_eq!(cluster.packets[1].presentation,Duration::from_millis(1));
        assert_eq!(&bytes[cluster.packets[1].body.clone()],&[0x56,0x78]);
        let mut no_time=vec![0x1f,0x43,0xb6,0x75,0xff];
        no_time.extend(block(1,0,0x80,&[1]));
        assert!(parse_webm_cluster(&no_time,&init).is_err());
        let mut wrong_track=vec![0x1f,0x43,0xb6,0x75,0xff];
        wrong_track.extend(element(&[0xe7],&[0]));
        wrong_track.extend(block(3,0,0x80,&[1]));
        assert!(parse_webm_cluster(&wrong_track,&init).is_err());
        let mut laced=bytes;
        let flag=laced.windows(4).position(|part|part==[0x81,0,0,0x80]).unwrap()+3;
        laced[flag]=0x82;
        assert!(parse_webm_cluster(&laced,&init).is_err());
    }
    #[test]
    fn webm_cluster_accepts_separate_video_and_audio_streams() {
        let init=parse_webm_init(&init()).unwrap();
        for (track,payload) in [(1,&[0x12,0x34][..]),(2,&[0x56,0x78][..])] {
            let mut cluster=vec![0x1f,0x43,0xb6,0x75,0xff];
            cluster.extend(element(&[0xe7],&[7]));
            cluster.extend(block(track,2,0x80,payload));
            let parsed=parse_webm_cluster(&cluster,&init).unwrap();
            assert_eq!(parsed.packets.len(),1);
            assert_eq!(parsed.packets[0].track,u64::from(track));
            assert_eq!(parsed.packets[0].presentation,Duration::from_millis(9));
            assert_eq!(&cluster[parsed.packets[0].body.clone()],payload);
        }
        let mut empty=vec![0x1f,0x43,0xb6,0x75,0xff];
        empty.extend(element(&[0xe7],&[7]));
        assert!(parse_webm_cluster(&empty,&init).is_err());
    }

    #[test]
    fn webm_incremental_ingest_preserves_split_packet_ranges_and_timestamps() {
        let initialization=init();
        let mut first=element(&[0xe7],&[7]);
        first.extend(block(1,2,0x80,&[0x12,0x34]));
        first.extend(block(2,3,0x80,&[0x56,0x78]));
        let first=element(&[0x1f,0x43,0xb6,0x75],&first);
        let mut second=element(&[0xe7],&[11]);
        second.extend(block(1,0,0x80,&[0x9a]));
        let second=element(&[0x1f,0x43,0xb6,0x75],&second);
        let mut bytes=initialization.clone();
        bytes.extend(&first);
        bytes.extend(&second);
        let mut ingest=WebmIngest::default();
        let mut chunks=Vec::new();
        for part in bytes.chunks(3) {
            chunks.extend(ingest.append(part).unwrap());
        }
        assert_eq!(ingest.initialization().unwrap().tracks.len(),2);
        assert_eq!(chunks.len(),2);
        assert_eq!(chunks[0].bytes,first);
        assert_eq!(chunks[1].bytes,second);
        let packets=&chunks[0].cluster.packets;
        assert_eq!(packets.len(),2);
        assert_eq!(packets[0].presentation,Duration::from_millis(9));
        assert_eq!(packets[1].presentation,Duration::from_millis(10));
        assert_eq!(&chunks[0].bytes[packets[0].body.clone()],&[0x12,0x34]);
        assert_eq!(&chunks[0].bytes[packets[1].body.clone()],&[0x56,0x78]);
        assert_eq!(chunks[1].cluster.packets[0].presentation,Duration::from_millis(11));
        let mut reversed=element(&[0xe7],&[8]);
        reversed.extend(block(1,0,0x80,&[0x12]));
        assert!(ingest.append(&element(&[0x1f,0x43,0xb6,0x75],&reversed)).is_err());
        assert!(ingest.append(&first).is_err(),"invalid stream must remain retired");
    }

    #[test]
    fn webm_incremental_ingest_rejects_oversize_and_unknown_cluster_boundaries() {
        let mut ingest=WebmIngest::default();
        assert!(ingest.append(&vec![0;WEBM_APPEND_LIMIT+1]).is_err());
        assert!(ingest.append(&init()).is_err(),"oversize must retire owner");
        let mut ingest=WebmIngest::default();
        ingest.append(&init()).unwrap();
        assert!(ingest.append(&[0x1f,0x43,0xb6,0x75,0xff]).is_err());
    }
}

#[cfg(test)]
#[path = "matroska_capacity_tests.rs"]
mod capacity_tests;

#[cfg(test)]
mod tests {
    use super::*;
    const FIXTURE: &[u8] = include_bytes!("../tools/fixtures/scene-av.mkv");
    fn read(bytes: Vec<u8>) -> Result<Asset, String> {
        load(
            bytes,
            media::Limits::default(),
            audio::Limits::default(),
            &|| Ok(()),
        )
    }
    #[test]
    fn matroska_real_tracks_share_timestamps_and_decode_original_packets() {
        let asset = read(FIXTURE.to_vec()).unwrap();
        assert_eq!(asset.video.clip.frame_count(), 6);
        assert_eq!(asset.audio.frames, 144000);
        assert_eq!(asset.video.clip.duration, Duration::from_secs(3));
        assert_eq!(asset.audio.duration, Duration::from_secs(3));
        let video = media::Clip::parse(
            include_bytes!("../tools/fixtures/scene-intra.ivf").to_vec(),
            media::Limits::default(),
            &|| Ok(()),
        )
        .unwrap();
        for index in 0..6 {
            let actual = asset.video.clip.decode(index, &|| Ok(())).unwrap();
            let reference = video.decode(index, &|| Ok(())).unwrap();
            assert_eq!(actual.pixels, reference.pixels);
            assert_eq!(
                asset
                    .video
                    .clip
                    .index_at(Duration::from_millis(index as u64 * 500)),
                index
            );
        }
        // The independently authored PCM signal crosses 6,000-frame packet
        // boundaries without resetting its oscillator or manufacturing silence.
        let block = asset.audio.decode(5990, 25, &|| Ok(())).unwrap();
        for n in 5990..6015 {
            let t = n as f64 / 48000.0;
            let left = (2800.0 * (2.0 * std::f64::consts::PI * 220.0 * t).sin()).round() as i16;
            assert_eq!(block[(n - 5990) * 2], left);
        }
    }
    fn replace_first(bytes: &mut [u8], old: &[u8], new: &[u8]) {
        let p = bytes.windows(old.len()).position(|b| b == old).unwrap();
        assert_eq!(old.len(), new.len());
        bytes[p..p + old.len()].copy_from_slice(new);
    }
    #[test]
    fn matroska_rejects_timing_lacing_encoding_and_identity_changes() {
        for (old, new) in [
            (&b"matroska"[..], &b"webmxxxx"[..]),
            (&b"V_VP8"[..], &b"V_VP9"[..]),
            (&[0x42,0xf2,0x81,4][..],&[0x42,0xf2,0x81,1][..]),
            (&[0x42,0xf3,0x81,8][..],&[0x42,0xf3,0x81,1][..]),
            (&[0x73,0xc5,0x81,2][..],&[0x73,0xc5,0x81,1][..]),
            (&[0x81,0,0,0x80][..],&[0x81,0xff,0xff,0x80][..]),
            (&[0x9c, 0x81, 0][..], &[0xb9, 0x81, 0][..]),
            (&[0x81, 0, 0, 0x80][..], &[0x81, 0, 0, 0x82][..]),
            (&[0xe7, 0x81, 0][..], &[0xe7, 0x81, 1][..]),
            (&[0x62, 0x64, 0x81, 16][..], &[0x62, 0x64, 0x81, 24][..]),
        ] {
            let mut bytes = FIXTURE.to_vec();
            replace_first(&mut bytes, old, new);
            assert!(read(bytes).is_err(), "mutation {old:?}");
        }
        for length in [0, 1, 4, 16, 40, FIXTURE.len() - 1] {
            assert!(read(FIXTURE[..length].to_vec()).is_err());
        }
        let mut bytes = FIXTURE.to_vec();
        let mut at = 0;
        vint(&bytes, &mut at, true).unwrap();
        bytes[at] = 0xff;
        assert!(matches!(read(bytes),Err(e) if e.contains("Unknown-sized")));
    }
    #[test]
    fn matroska_small_profiles_cancellation_and_bad_vints_fail_cleanly() {
        let vl = media::Limits {
            frames: 2,
            ..media::Limits::default()
        };
        assert!(load(FIXTURE.to_vec(), vl, audio::Limits::default(), &|| Ok(())).is_err());
        let al = audio::Limits {
            channels: 1,
            ..audio::Limits::default()
        };
        assert!(load(FIXTURE.to_vec(), media::Limits::default(), al, &|| Ok(())).is_err());
        let al = audio::Limits {
            input_bytes: 100,
            ..audio::Limits::default()
        };
        assert!(load(FIXTURE.to_vec(), media::Limits::default(), al, &|| Ok(())).is_err());
        let checks = std::cell::Cell::new(0);
        let result = load(
            FIXTURE.to_vec(),
            media::Limits::default(),
            audio::Limits::default(),
            &|| {
                checks.set(checks.get() + 1);
                if checks.get() > 15 {
                    Err("cancelled-original-fixture".into())
                } else {
                    Ok(())
                }
            },
        );
        assert!(matches!(result,Err(ref e) if e=="cancelled-original-fixture"));
        for data in [&[0u8][..], &[0x40][..], &[0x1f, 0xff][..]] {
            assert!(vint(data, &mut 0, false).is_err());
        }
        assert!(read(FIXTURE.to_vec()).is_ok());
    }

    #[test]
    fn matroska_dependent_vp8_and_pcm_match_original_standalone_tracks() {
        let bytes=include_bytes!("../tools/fixtures/scene-inter-av.mkv");
        let asset=load(bytes.to_vec(),media::Limits::default(),audio::Limits::default(),&||Ok(())).unwrap();
        let clip=media::Clip::parse(include_bytes!("../tools/fixtures/scene-inter.ivf").to_vec(),media::Limits::default(),&||Ok(())).unwrap();
        assert_eq!(asset.video.clip.frame_count(),24);assert_eq!(asset.video.clip.duration,Duration::from_secs(3));
        for index in [0,7,12,17,23,2] {
            assert_eq!(asset.video.clip.decode(index,&||Ok(())).unwrap().pixels,clip.decode(index,&||Ok(())).unwrap().pixels);
        }
        // The existing audio acceptance owns sample/device clock behavior; this
        // checks the exact demuxed original PCM data independently of video.
        assert_eq!(asset.audio.duration,Duration::from_secs(3));
        assert_eq!((asset.audio.channels,asset.audio.sample_rate,asset.audio.frames),(2,48000,144000));
        let pcm=include_bytes!("../tools/fixtures/scene-inter-av.pcm");let mut frame=0u64;
        while frame<asset.audio.frames {
            let block=asset.audio.decode(frame,asset.audio.decode_block_frames(),&||Ok(())).unwrap();
            assert!(!block.is_empty());let start=frame as usize*4;
            for(sample,bytes)in block.iter().zip(pcm[start..start+block.len()*2].chunks_exact(2)) {
                assert_eq!(*sample,i16::from_le_bytes([bytes[0],bytes[1]]));
            }
            frame+=block.len() as u64/2;
        }
        for index in 0..24 {assert_eq!(asset.audio.frame_at(Duration::from_millis(index*125)),index*6000);}

    }
}
