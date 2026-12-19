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

/// The next uncompressed fields needed before the entropy-coded header.
/// This is metadata only; it cannot produce decoded pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct KeyframeDecodePrefix {
    pub frame_context: u8,
    pub loop_filter_level: u8,
    pub loop_filter_sharpness: u8,
    pub loop_filter_delta_enabled: bool,
    pub base_quantizer: u8,
    pub y_dc_delta: i8,
    pub uv_dc_delta: i8,
    pub uv_ac_delta: i8,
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
    fn signed(&mut self,count:usize)->Result<i8,String> {
        let magnitude=self.take(count)? as i8;
        Ok(if self.take(1)?!=0 {-magnitude} else {magnitude})
    }
}

fn delta_quantizer(bits:&mut Bits<'_>)->Result<i8,String> {
    if bits.take(1)?!=0 {bits.signed(4)} else {Ok(0)}
}

/// Inspect the frame-context, loop-filter and quantizer syntax after the
/// already validated profile-0 keyframe dimensions. Later header sections
/// and entropy decoding remain separate work.
pub(crate) fn parse_keyframe_decode_prefix(data:&[u8])->Result<KeyframeDecodePrefix,String> {
    let header=parse_keyframe_header(data)?;
    let mut bits=Bits{data,offset:header.bits_consumed};
    if !header.error_resilient {
        bits.take(1)?; // refresh_frame_context
        bits.take(1)?; // frame_parallel_decoding_mode
    }
    let frame_context=bits.take(2)? as u8;
    let loop_filter_level=bits.take(6)? as u8;
    let loop_filter_sharpness=bits.take(3)? as u8;
    let loop_filter_delta_enabled=bits.take(1)?!=0;
    if loop_filter_delta_enabled && bits.take(1)?!=0 {
        for _ in 0..4 {if bits.take(1)?!=0 {bits.signed(6)?;}}
        for _ in 0..2 {if bits.take(1)?!=0 {bits.signed(6)?;}}
    }
    let base_quantizer=bits.take(8)? as u8;
    let y_dc_delta=delta_quantizer(&mut bits)?;
    let uv_dc_delta=delta_quantizer(&mut bits)?;
    let uv_ac_delta=delta_quantizer(&mut bits)?;
    Ok(KeyframeDecodePrefix{frame_context,loop_filter_level,loop_filter_sharpness,
        loop_filter_delta_enabled,base_quantizer,y_dc_delta,uv_dc_delta,uv_ac_delta,
        bits_consumed:bits.offset})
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
    fn extend(width:u16,height:u16,fields:&[(u32,usize)])->Vec<u8> {
        let base=keyframe(width,height);
        let mut bits:Vec<u8>=(0..69).map(|i|(base[i/8]>>(7-i%8))&1).collect();
        for &(value,count) in fields {
            for shift in (0..count).rev() {bits.push(((value>>shift)&1) as u8)}
        }
        let mut out=vec![0u8;bits.len().div_ceil(8)];
        for (i,bit) in bits.into_iter().enumerate() {out[i/8]|=bit<<(7-i%8)}
        out
    }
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
    #[test]
    fn profile_zero_loop_filter_and_quantizer_prefix() {
        // Frame-context flags, context index, level, sharpness, delta flags,
        // base quantizer and three optional signed quantizer deltas.
        let plain=extend(640,360,&[(0,1),(1,1),(2,2),(37,6),(5,3),(0,1),
            (91,8),(0,1),(0,1),(0,1)]);
        let p=parse_keyframe_decode_prefix(&plain).unwrap();
        assert_eq!(p,KeyframeDecodePrefix{frame_context:2,loop_filter_level:37,
            loop_filter_sharpness:5,loop_filter_delta_enabled:false,base_quantizer:91,
            y_dc_delta:0,uv_dc_delta:0,uv_ac_delta:0,bits_consumed:94});
        for end in 0..plain.len()-1 {
            assert!(parse_keyframe_decode_prefix(&plain[..end]).is_err());
        }
        // Updated ref/mode deltas: one negative ref delta, all others absent.
        let updated=extend(64,64,&[(0,1),(0,1),(1,2),(2,6),(0,3),(1,1),(1,1),
            (1,1),(7,6),(1,1),(0,1),(0,1),(0,1),(0,1),(0,1),
            (0,8),(1,1),(3,4),(1,1),(1,1),(2,4),(0,1),(0,1)]);
        let p=parse_keyframe_decode_prefix(&updated).unwrap();
        assert_eq!(p.frame_context,1);
        assert!(p.loop_filter_delta_enabled);
        assert_eq!((p.y_dc_delta,p.uv_dc_delta,p.uv_ac_delta),(-3,2,0));
    }
}
