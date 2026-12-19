//! Original bounded VP9 keyframe header inspection. This does not decode
//! pixels, reference frames or entropy-coded data and cannot admit playback.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct KeyframeHeader {
    pub width: u16,
    pub height: u16,
    pub render_width: u16,
    pub render_height: u16,
    pub show_frame: bool,
    pub error_resilient: bool,
    pub color_space: u8,
    pub full_range: bool,
    pub bits_consumed: usize,
}

struct Bits<'a> {
    data: &'a [u8],
    offset: usize,
}
impl Bits<'_> {
    fn take(&mut self,count:usize)->Result<u32,String> {
        if count>24||self.offset.checked_add(count).is_none_or(|end|end>self.data.len()*8) {
            return Err("Truncated VP9 uncompressed header.".into())
        }
        let mut value=0u32;
        for _ in 0..count {
            let byte=self.data[self.offset/8];
            value=(value<<1)|u32::from((byte>>(7-self.offset%8))&1);
            self.offset+=1;
        }
        Ok(value)
    }
}

/// Read the independently specified prefix of an 8-bit 4:2:0 keyframe.
/// Other frames and profiles remain unsupported until their real decoder exists.
pub(crate) fn parse_keyframe_header(data:&[u8])->Result<KeyframeHeader,String> {
    if data.is_empty()||data.len()>8*1024*1024 {return Err("VP9 packet size exceeds allowance.".into())}
    let mut bits=Bits{data,offset:0};
    if bits.take(2)?!=2 {return Err("Invalid VP9 frame marker.".into())}
    let low=bits.take(1)?;
    let high=bits.take(1)?;
    let profile=(high<<1)|low;
    if profile==3 && bits.take(1)?!=0 {return Err("Invalid VP9 reserved profile bit.".into())}
    if bits.take(1)?!=0 {return Err("VP9 show-existing frame requires reference decoding.".into())}
    if bits.take(1)?!=0 {return Err("VP9 inter frame requires reference decoding.".into())}
    let show_frame=bits.take(1)?!=0;
    let error_resilient=bits.take(1)?!=0;
    if profile!=0 {return Err("Only VP9 profile 0 header inspection is implemented.".into())}
    if [bits.take(8)?,bits.take(8)?,bits.take(8)?]!=[0x49,0x83,0x42] {
        return Err("Invalid VP9 keyframe sync code.".into())
    }
    let color_space=bits.take(3)? as u8;
    if color_space>=6 {return Err("VP9 profile 0 has an invalid or unsupported color space.".into())}
    let full_range=bits.take(1)?!=0;
    let width=bits.take(16)?+1;
    let height=bits.take(16)?+1;
    if width>8192||height>8192||width*height>16*1024*1024 {
        return Err("VP9 keyframe dimensions exceed allowance.".into())
    }
    let render_different=bits.take(1)?!=0;
    let (render_width,render_height)=if render_different {
        (bits.take(16)?+1,bits.take(16)?+1)
    } else {(width,height)};
    if render_width>8192||render_height>8192 {
        return Err("VP9 render dimensions exceed allowance.".into())
    }
    Ok(KeyframeHeader{
        width:width as u16,height:height as u16,
        render_width:render_width as u16,render_height:render_height as u16,
        show_frame,error_resilient,color_space,full_range,bits_consumed:bits.offset,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn keyframe(width:u16,height:u16)->Vec<u8> {
        // Fixed profile-0 marker, visible keyframe and sync code from the
        // published VP9 syntax. The rest is a compact authored header vector.
        let mut bits=Vec::new();
        for (value,count) in [(2,2),(0,1),(0,1),(0,1),(0,1),(1,1),(0,1),
            (0x49,8),(0x83,8),(0x42,8),(2,3),(0,1),
            (u32::from(width-1),16),(u32::from(height-1),16),(0,1)] {
            for shift in (0..count).rev() {bits.push(((value>>shift)&1) as u8)}
        }
        let mut out=vec![0u8;bits.len().div_ceil(8)];
        for (index,bit) in bits.into_iter().enumerate() {out[index/8]|=bit<<(7-index%8)}
        out
    }
    #[test]
    fn profile_zero_keyframe_header_reads_dimensions_and_rejects_bad_sync() {
        let bytes=keyframe(640,360);
        assert_eq!(&bytes[..4],&[0x82,0x49,0x83,0x42]);
        assert_eq!(parse_keyframe_header(&bytes).unwrap(),KeyframeHeader{
            width:640,height:360,render_width:640,render_height:360,
            show_frame:true,error_resilient:false,color_space:2,full_range:false,
            bits_consumed:69,
        });
        for end in 0..bytes.len() {assert!(parse_keyframe_header(&bytes[..end]).is_err())}
        let mut wrong=bytes.clone();wrong[1]=0;
        assert!(parse_keyframe_header(&wrong).is_err());
        let mut wrong=bytes.clone();wrong[0]=0;
        assert!(parse_keyframe_header(&wrong).is_err());
        let mut wrong=bytes;wrong[0]|=0x04;
        assert!(parse_keyframe_header(&wrong).is_err());
    }
}
