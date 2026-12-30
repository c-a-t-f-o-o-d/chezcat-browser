//! One non-multiplexed logical Vorbis stream per link, including continued packets.
use super::*;
fn take<'a>(s: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (a, v) = s.split_at_checked(n).ok_or(Error::End)?;
    *s = v;
    Ok(a)
}
pub(super) fn crc(bytes: &[u8], b: &mut Budget<'_>) -> Result<u32> {
    let mut c = 0u32;
    for (i, &x) in bytes.iter().enumerate() {
        b.step()?;
        if !(22..26).contains(&i) {
            c ^= u32::from(x) << 24
        }
        for _ in 0..8 {
            c = if c >> 31 != 0 {
                (c << 1) ^ 0x04c11db7
            } else {
                c << 1
            }
        }
    }
    Ok(c)
}
#[derive(Debug)]
pub struct Packet {
    pub bytes: Vec<u8>,
    pub granule: Option<u64>,
}
#[derive(Debug)]
pub struct Link {
    pub serial: u32,
    pub packets: Vec<Packet>,
}
pub fn unpack(mut bytes: &[u8], b: &mut Budget<'_>) -> Result<Vec<Link>> {
    b.check(bytes)?;
    let mut out = vec![];
    let mut pending = vec![];
    let mut packets = vec![];
    let mut serial = None;
    let mut seq = 0;
    while !bytes.is_empty() {
        b.step()?;
        let before = bytes;
        let h = take(&mut bytes, 27)?;
        need(&h[..5] == b"OggS\0", Error::Page)?;
        let flags = h[5];
        let granule = u64::from_le_bytes(h[6..14].try_into().map_err(|_| Error::End)?);
        let mut nums = h[14..26]
            .chunks_exact(4)
            .map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]));
        let id = nums.next().ok_or(Error::Page)?;
        let page = nums.next().ok_or(Error::Page)?;
        let expected = nums.next().ok_or(Error::Page)?;
        let bos = flags & 2 != 0;
        let eos = flags & 4 != 0;
        need(
            flags < 8
                && bos == serial.is_none()
                && (flags & 1 != 0) == !pending.is_empty()
                && page == seq
                && serial.is_none_or(|x| x == id),
            Error::Page,
        )?;
        serial = Some(id);
        seq = seq.wrapping_add(1);
        let start = packets.len();
        let lace = take(&mut bytes, h[26] as usize)?;
        for &length in lace {
            b.step()?;
            let chunk = take(&mut bytes, length as usize)?;
            b.reserve(chunk.len())?;
            pending.try_reserve(chunk.len()).map_err(|_| Error::Limit)?;
            pending.extend_from_slice(chunk);
            if length < 255 {
                b.add(
                    &mut packets,
                    Packet {
                        bytes: std::mem::take(&mut pending),
                        granule: None,
                    },
                )?
            }
        }
        need(
            crc(&before[..before.len() - bytes.len()], b)? == expected,
            Error::Checksum,
        )?;
        if packets.len() > start {
            let last = packets.last_mut().ok_or(Error::Page)?;
            last.granule = (granule != u64::MAX).then_some(granule)
        }
        if bos {
            need(
                packets.len() == 1 && pending.is_empty() && granule == 0,
                Error::Page,
            )?
        }
        if start < 3 && packets.len() >= 3 {
            need(packets.len() == 3 && pending.is_empty(), Error::Page)?
        }
        if eos {
            need(pending.is_empty() && packets.len() >= 3, Error::Page)?;
            b.add(
                &mut out,
                Link {
                    serial: id,
                    packets: std::mem::take(&mut packets),
                },
            )?;
            serial = None;
            seq = 0
        }
    }
    need(serial.is_none() && !out.is_empty(), Error::Page)?;
    Ok(out)
}
impl Link {
    pub fn decode(&self, b: &mut Budget<'_>) -> Result<(Identification, Vec<f32>)> {
        let p = &self.packets;
        need(p.len() >= 3, Error::Header)?;
        let mut d = Decoder::new(&p[0].bytes, &p[1].bytes, &p[2].bytes, b)?;
        let mut pcm = vec![];
        let mut first = true;
        for (i, packet) in p.iter().enumerate().skip(3) {
            let block = d.packet(&packet.bytes, b)?;
            pcm.try_reserve(block.len()).map_err(|_| Error::Limit)?;
            pcm.extend(block);
            if let Some(g) = packet.granule {
                let samples = usize::try_from(g)
                    .map_err(|_| Error::Range)?
                    .checked_mul(d.info.channels)
                    .ok_or(Error::Range)?;
                if samples < pcm.len() {
                    if i + 1 == p.len() {
                        pcm.truncate(samples)
                    } else if first {
                        pcm.drain(..pcm.len() - samples);
                    } else {
                        return Err(Error::Page);
                    }
                }
                first = false
            }
        }
        Ok((d.info, pcm))
    }
}
