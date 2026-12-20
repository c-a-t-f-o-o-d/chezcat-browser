//! Original bounded VP9 keyframe syntax and 4×4 reconstruction primitives.
//! Complete tiles and frames, reference pictures, and playback remain absent.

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

/// Bounded uncompressed keyframe syntax and the offset of the arithmetic
/// coded header. No entropy or pixel decoding is implied by this structure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CompleteKeyframeHeader {
    pub frame: KeyframeHeader,
    pub decode: KeyframeDecodePrefix,
    pub segmentation_enabled: bool,
    pub segmentation_tree_probs: [u8;7],
    pub segmentation_pred_probs: [u8;3],
    pub segment_features: [[Option<i16>;4];8],
    pub tile_cols_log2: u8,
    pub tile_rows_log2: u8,
    pub compressed_header_bytes: u16,
    pub compressed_header_offset: usize,
}

/// Byte range of one entropy-coded tile in raster order. Tile contents are
/// deliberately opaque until the in-house coefficient decoder is available.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KeyframeTile {
    pub row: u8,
    pub col: u8,
    pub bytes: std::ops::Range<usize>,
}

/// Partition a validated keyframe packet after its compressed header. VP9
/// stores a big-endian 32-bit byte count before every tile except the last.
/// The last tile consumes exactly the packet remainder.
pub(crate) fn parse_keyframe_tiles(data:&[u8])->Result<Vec<KeyframeTile>,String> {
    let header=parse_complete_keyframe_header(data)?;
    let mut at=header.compressed_header_offset
        .checked_add(usize::from(header.compressed_header_bytes))
        .ok_or("VP9 tile offset overflow.")?;
    let rows=1usize<<header.tile_rows_log2;
    let cols=1usize<<header.tile_cols_log2;
    let count=rows.checked_mul(cols).filter(|&n|n<=256)
        .ok_or("VP9 tile count exceeds allowance.")?;
    let mut tiles=Vec::with_capacity(count);
    for index in 0..count {
        let size=if index+1==count {
            data.len().checked_sub(at).ok_or("VP9 tile offset exceeds packet.")?
        } else {
            let prefix=data.get(at..at+4).ok_or("Truncated VP9 tile size.")?;
            at+=4;
            u32::from_be_bytes(prefix.try_into().unwrap()) as usize
        };
        if size==0 {return Err("Empty VP9 tile.".into())}
        let end=at.checked_add(size).filter(|&end|end<=data.len())
            .ok_or("VP9 tile size exceeds packet.")?;
        tiles.push(KeyframeTile{row:(index/cols) as u8,col:(index%cols) as u8,bytes:at..end});
        at=end;
    }
    Ok(tiles)
}

/// The specified 4-point VP9 inverse DCT for 8-bit profile-0 residuals.
/// Inputs and each butterfly output must fit the signed 16-bit conformance
/// range. The caller supplies already dequantized coefficients.
fn inverse_dct4_1d(input:[i32;4])->Result<[i32;4],String> {
    let signed16=|value:i64| i16::try_from(value).map(i32::from)
        .map_err(|_|"VP9 inverse transform exceeds 8-bit profile range.".to_owned());
    let round14=|value:i64| (value+8192)>>14;
    for value in input {signed16(i64::from(value))?;}
    let [a,c,b,d]=input; // bit-reversed permutation: 0, 2, 1, 3
    let t0=signed16(round14(i64::from(a+b)*11585))?;
    let t1=signed16(round14(i64::from(a-b)*11585))?;
    let t2=signed16(round14(i64::from(c)*6270-i64::from(d)*15137))?;
    let t3=signed16(round14(i64::from(c)*15137+i64::from(d)*6270))?;
    Ok([
        signed16(i64::from(t0+t3))?,
        signed16(i64::from(t1+t2))?,
        signed16(i64::from(t1-t2))?,
        signed16(i64::from(t0-t3))?,
    ])
}

/// Apply the VP9 4×4 DCT_DCT inverse transform to dequantized coefficients
/// in raster order. The result is signed pixel residuals, not display pixels.
pub(crate) fn inverse_dct4x4(coefficients:[i32;16])->Result<[i32;16],String> {
    let mut intermediate=[0i32;16];
    for row in 0..4 {
        let at=row*4;
        let transformed=inverse_dct4_1d(coefficients[at..at+4].try_into().unwrap())?;
        intermediate[at..at+4].copy_from_slice(&transformed);
    }
    let mut residual=[0i32;16];
    for col in 0..4 {
        let transformed=inverse_dct4_1d(std::array::from_fn(|row|intermediate[row*4+col]))?;
        for row in 0..4 {residual[row*4+col]=(transformed[row]+8)>>4;}
    }
    Ok(residual)
}

/// Reconstruct one 8-bit 4×4 DCT_DCT block from entropy-decoded tokens and
/// predicted samples. The caller supplies the plane and segment's DC and AC
/// quantizers after applying the frame's quantizer index and deltas.
pub(crate) fn reconstruct_dct4x4(
    tokens:[i32;16],dc_quant:u16,ac_quant:u16,prediction:[u8;16],
)->Result<[u8;16],String> {
    if dc_quant==0 || ac_quant==0 {
        return Err("Zero VP9 quantizer.".into());
    }
    let mut dequantized=[0i32;16];
    for (index,&token) in tokens.iter().enumerate() {
        let quant=if index==0 {dc_quant} else {ac_quant};
        let value=token.checked_mul(i32::from(quant))
            .ok_or("VP9 dequantized coefficient overflow.")?;
        // The 8-bit profile requires signed 16-bit dequantized coefficients.
        i16::try_from(value).map_err(|_|"VP9 dequantized coefficient exceeds profile range.")?;
        dequantized[index]=value;
    }
    let residual=inverse_dct4x4(dequantized)?;
    Ok(std::array::from_fn(|index| {
        (i32::from(prediction[index])+residual[index]).clamp(0,255) as u8
    }))
}

/// VP9 8-bit DC and AC quantizer values from the bitstream specification,
/// section 8.6.1. Higher bit-depth tables are deliberately unsupported.
const DC_QLOOKUP_8BIT:[u16;256]=[
    4, 8, 8, 9, 10, 11, 12, 12, 13, 14, 15, 16,
    17, 18, 19, 19, 20, 21, 22, 23, 24, 25, 26, 26,
    27, 28, 29, 30, 31, 32, 32, 33, 34, 35, 36, 37,
    38, 38, 39, 40, 41, 42, 43, 43, 44, 45, 46, 47,
    48, 48, 49, 50, 51, 52, 53, 53, 54, 55, 56, 57,
    57, 58, 59, 60, 61, 62, 62, 63, 64, 65, 66, 66,
    67, 68, 69, 70, 70, 71, 72, 73, 74, 74, 75, 76,
    77, 78, 78, 79, 80, 81, 81, 82, 83, 84, 85, 85,
    87, 88, 90, 92, 93, 95, 96, 98, 99, 101, 102, 104,
    105, 107, 108, 110, 111, 113, 114, 116, 117, 118, 120, 121,
    123, 125, 127, 129, 131, 134, 136, 138, 140, 142, 144, 146,
    148, 150, 152, 154, 156, 158, 161, 164, 166, 169, 172, 174,
    177, 180, 182, 185, 187, 190, 192, 195, 199, 202, 205, 208,
    211, 214, 217, 220, 223, 226, 230, 233, 237, 240, 243, 247,
    250, 253, 257, 261, 265, 269, 272, 276, 280, 284, 288, 292,
    296, 300, 304, 309, 313, 317, 322, 326, 330, 335, 340, 344,
    349, 354, 359, 364, 369, 374, 379, 384, 389, 395, 400, 406,
    411, 417, 423, 429, 435, 441, 447, 454, 461, 467, 475, 482,
    489, 497, 505, 513, 522, 530, 539, 549, 559, 569, 579, 590,
    602, 614, 626, 640, 654, 668, 684, 700, 717, 736, 755, 775,
    796, 819, 843, 869, 896, 925, 955, 988, 1022, 1058, 1098, 1139,
    1184, 1232, 1282, 1336,
];
const AC_QLOOKUP_8BIT:[u16;256]=[
    4, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18,
    19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30,
    31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42,
    43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54,
    55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66,
    67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78,
    79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90,
    91, 92, 93, 94, 95, 96, 97, 98, 99, 100, 101, 102,
    104, 106, 108, 110, 112, 114, 116, 118, 120, 122, 124, 126,
    128, 130, 132, 134, 136, 138, 140, 142, 144, 146, 148, 150,
    152, 155, 158, 161, 164, 167, 170, 173, 176, 179, 182, 185,
    188, 191, 194, 197, 200, 203, 207, 211, 215, 219, 223, 227,
    231, 235, 239, 243, 247, 251, 255, 260, 265, 270, 275, 280,
    285, 290, 295, 300, 305, 311, 317, 323, 329, 335, 341, 347,
    353, 359, 366, 373, 380, 387, 394, 401, 408, 416, 424, 432,
    440, 448, 456, 465, 474, 483, 492, 501, 510, 520, 530, 540,
    550, 560, 571, 582, 593, 604, 615, 627, 639, 651, 663, 676,
    689, 702, 715, 729, 743, 757, 771, 786, 801, 816, 832, 848,
    864, 881, 898, 915, 933, 951, 969, 988, 1007, 1026, 1046, 1066,
    1087, 1108, 1129, 1151, 1173, 1196, 1219, 1243, 1267, 1292, 1317, 1343,
    1369, 1396, 1423, 1451, 1479, 1508, 1537, 1567, 1597, 1628, 1660, 1692,
    1725, 1759, 1793, 1828,
];

/// Select a plane's quantizers after the caller resolves segmentation to its
/// effective block index. The uncompressed frame header supplies plane deltas.
pub(crate) fn frame_quantizers_8bit(
    prefix:&KeyframeDecodePrefix,effective_qindex:u8,plane:u8,
)->Result<(u16,u16),String> {
    if plane>2 {return Err("Invalid VP9 plane.".into());}
    let index=i16::from(effective_qindex);
    let (dc_delta,ac_delta)=if plane==0 {
        (prefix.y_dc_delta,0)
    } else {
        (prefix.uv_dc_delta,prefix.uv_ac_delta)
    };
    let dc_index=(index+i16::from(dc_delta)).clamp(0,255) as usize;
    let ac_index=(index+i16::from(ac_delta)).clamp(0,255) as usize;
    Ok((DC_QLOOKUP_8BIT[dc_index],AC_QLOOKUP_8BIT[ac_index]))
}

/// Reconstruct one 4×4 block using its frame header quantizer deltas. The
/// caller must supply the block's effective index and predicted samples.
pub(crate) fn reconstruct_keyframe_dct4x4(
    tokens:[i32;16],prefix:&KeyframeDecodePrefix,effective_qindex:u8,
    plane:u8,prediction:[u8;16],
)->Result<[u8;16],String> {
    let (dc,ac)=frame_quantizers_8bit(prefix,effective_qindex,plane)?;
    reconstruct_dct4x4(tokens,dc,ac,prediction)
}

#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(crate) enum Intra4x4Mode {
    Dc, Vertical, Horizontal, TrueMotion, D45, D63, D117, D135, D153, D207,
}

/// Predict one 8-bit 4×4 intra block from already reconstructed neighbors.
/// At frame edges VP9 substitutes 127 above, 129 to the left and a defined
/// top-left sample. The caller supplies only neighbors valid at this block.
pub(crate) fn predict_intra4x4(
    mode:Intra4x4Mode,above:Option<[u8;4]>,left:Option<[u8;4]>,
    top_left:Option<u8>,
)->Result<[u8;16],String> {
    predict_intra4x4_with_above_right(mode,above,None,left,top_left)
}

/// The 4 samples to the right of `above` are supplied only when the caller
/// knows this block is not on the coded block's right edge. Otherwise VP9
/// repeats the last above sample. The caller supplies reconstructed neighbors.
pub(crate) fn predict_intra4x4_with_above_right(
    mode:Intra4x4Mode,above:Option<[u8;4]>,above_right:Option<[u8;4]>,
    left:Option<[u8;4]>,top_left:Option<u8>,
)->Result<[u8;16],String> {
    if above.is_none() && above_right.is_some() {
        return Err("VP9 above-right samples without above samples.".into());
    }
    let needs_corner=matches!(mode,Intra4x4Mode::TrueMotion|Intra4x4Mode::D117
        |Intra4x4Mode::D135|Intra4x4Mode::D153);
    if needs_corner && above.is_some() && left.is_some() && top_left.is_none() {
        return Err("Missing VP9 top-left intra sample.".into());
    }
    let top_left=if above.is_some() && left.is_some() {
        top_left.unwrap_or(128)
    } else if above.is_some() {129} else {127};
    let above_values=above.unwrap_or([127;4]);
    let left_values=left.unwrap_or([129;4]);
    let mut extended=[above_values[3];8];
    extended[..4].copy_from_slice(&above_values);
    if let Some(right)=above_right {extended[4..].copy_from_slice(&right);}
    let a=|index:isize|->u32 {
        if index<0 {u32::from(top_left)} else {u32::from(extended[index as usize])}
    };
    let l=|index:usize|->u32 {u32::from(left_values[index])};
    let round2=|value:u32|->u8 {((value+1)>>1) as u8};
    let round4=|value:u32|->u8 {((value+2)>>2) as u8};
    let dc=match (above,left) {
        (Some(a),Some(l)) => {
            let sum:u32=a.into_iter().chain(l).map(u32::from).sum();
            ((sum+4)>>3) as u8
        }
        (Some(a),None)|(None,Some(a)) => {
            let sum:u32=a.into_iter().map(u32::from).sum();
            ((sum+2)>>2) as u8
        }
        (None,None)=>128,
    };
    let mut predicted=std::array::from_fn(|index| {
        let row=index/4;let col=index%4;
        match mode {
            Intra4x4Mode::Dc=>dc,
            Intra4x4Mode::Vertical=>above_values[col],
            Intra4x4Mode::Horizontal=>left_values[row],
            Intra4x4Mode::TrueMotion=>(i16::from(above_values[col])
                +i16::from(left_values[row])-i16::from(top_left)).clamp(0,255) as u8,
            _=>0,
        }
    });
    macro_rules! set {($row:expr,$col:expr,$value:expr)=>{predicted[$row*4+$col]=$value};}
    match mode {
        Intra4x4Mode::D45=>for row in 0..4 {for col in 0..4 {
            let index=row+col;
            let value=if index+2<8 {
                round4(a(index as isize)+2*a(index as isize+1)+a(index as isize+2))
            } else {extended[7]};
            set!(row,col,value);
        }},
        Intra4x4Mode::D63=>for row in 0..4 {for col in 0..4 {
            let index=row/2+col;
            let value=if row&1==0 {round2(a(index as isize)+a(index as isize+1))}
                else {round4(a(index as isize)+2*a(index as isize+1)+a(index as isize+2))};
            set!(row,col,value);
        }},
        Intra4x4Mode::D207=>{
            for col in 0..4 {set!(3,col,left_values[3]);}
            for row in 0..3 {set!(row,0,round2(l(row)+l(row+1)));}
            for row in 0..2 {set!(row,1,round4(l(row)+2*l(row+1)+l(row+2)));}
            set!(2,1,round4(l(2)+3*l(3)));
            for row in (0..3).rev() {for col in 2..4 {
                let value=predicted[(row+1)*4+col-2];set!(row,col,value);
            }}
        },
        Intra4x4Mode::D117=>{
            for col in 0..4 {set!(0,col,round2(a(col as isize-1)+a(col as isize)));}
            set!(1,0,round4(l(0)+2*a(-1)+a(0)));
            for col in 1..4 {
                set!(1,col,round4(a(col as isize-2)+2*a(col as isize-1)+a(col as isize)));
            }
            set!(2,0,round4(a(-1)+2*l(0)+l(1)));
            set!(3,0,round4(l(0)+2*l(1)+l(2)));
            for row in 2..4 {for col in 1..4 {
                let value=predicted[(row-2)*4+col-1];set!(row,col,value);
            }}
        },
        Intra4x4Mode::D135=>{
            set!(0,0,round4(l(0)+2*a(-1)+a(0)));
            for col in 1..4 {
                set!(0,col,round4(a(col as isize-2)+2*a(col as isize-1)+a(col as isize)));
            }
            set!(1,0,round4(a(-1)+2*l(0)+l(1)));
            for row in 2..4 {set!(row,0,round4(l(row-2)+2*l(row-1)+l(row)));}
            for row in 1..4 {for col in 1..4 {
                let value=predicted[(row-1)*4+col-1];set!(row,col,value);
            }}
        },
        Intra4x4Mode::D153=>{
            set!(0,0,round2(l(0)+a(-1)));
            for row in 1..4 {set!(row,0,round2(l(row-1)+l(row)));}
            set!(0,1,round4(l(0)+2*a(-1)+a(0)));
            set!(1,1,round4(a(-1)+2*l(0)+l(1)));
            for row in 2..4 {set!(row,1,round4(l(row-2)+2*l(row-1)+l(row)));}
            for col in 2..4 {
                set!(0,col,round4(a(col as isize-3)+2*a(col as isize-2)+a(col as isize-1)));
            }
            for row in 1..4 {for col in 2..4 {
                let value=predicted[(row-1)*4+col-2];set!(row,col,value);
            }}
        },
        _=>{},
    }
    Ok(predicted)
}

/// Apply the frame's 8-bit quantizers and DCT residual to an intra predictor.
pub(crate) fn reconstruct_intra_dct4x4(
    tokens:[i32;16],prefix:&KeyframeDecodePrefix,effective_qindex:u8,
    plane:u8,mode:Intra4x4Mode,above:Option<[u8;4]>,
    left:Option<[u8;4]>,top_left:Option<u8>,
)->Result<[u8;16],String> {
    reconstruct_intra_dct4x4_with_above_right(tokens,prefix,effective_qindex,
        plane,mode,above,None,left,top_left)
}

pub(crate) fn reconstruct_intra_dct4x4_with_above_right(
    tokens:[i32;16],prefix:&KeyframeDecodePrefix,effective_qindex:u8,
    plane:u8,mode:Intra4x4Mode,above:Option<[u8;4]>,above_right:Option<[u8;4]>,
    left:Option<[u8;4]>,top_left:Option<u8>,
)->Result<[u8;16],String> {
    let prediction=predict_intra4x4_with_above_right(mode,above,above_right,left,top_left)?;
    reconstruct_keyframe_dct4x4(tokens,prefix,effective_qindex,plane,prediction)
}
/// Read the magnitude for a nonzero VP9 coefficient token in an 8-bit stream.
/// Token 1..4 is literal; 5..10 selects one of the specified extra-bit
/// categories. The token tree, sign and scan order are separate decoder steps.
pub(crate) fn read_coefficient_magnitude(
    decoder:&mut BoolDecoder<'_>,token:u8,
)->Result<u32,String> {
    const CAT_PROBS:[&[u8];7]=[
        &[],&[159],&[165,145],&[173,148,140],
        &[176,155,140,135],&[180,157,141,134,130],
        &[254,254,254,252,249,243,230,196,177,153,140,133,130,129],
    ];
    if (1..=4).contains(&token) {return Ok(u32::from(token))}
    let (base,category)=match token {
        5=>(5,1),6=>(7,2),7=>(11,3),8=>(19,4),
        9=>(35,5),10=>(67,6),
        _=>return Err("Invalid VP9 coefficient token category.".into()),
    };
    let probabilities=CAT_PROBS[category];
    let mut extra=0u32;
    for &probability in probabilities {
        extra=(extra<<1)|u32::from(decoder.read_bool(probability)?);
    }
    Ok(base+extra)
}

/// The three 4×4 coefficient scans in the VP9 bitstream specification.
pub(crate) const DEFAULT_SCAN_4X4:[u8;16]=[
    0,4,1,5,8,2,12,9,3,6,13,10,7,14,11,15,
];
pub(crate) const ROW_SCAN_4X4:[u8;16]=[
    0,1,4,2,5,3,6,8,9,7,12,10,13,11,14,15,
];
pub(crate) const COL_SCAN_4X4:[u8;16]=[
    0,4,8,1,12,5,9,2,13,6,10,3,7,14,11,15,
];

/// Decode one token from the specified VP9 ten-node tree. The caller supplies
/// the already selected probabilities for its frame, plane, band and context.
pub(crate) fn read_coefficient_token(
    decoder:&mut BoolDecoder<'_>,probabilities:[u8;10],
)->Result<u8,String> {
    const TREE:[i8;20]=[
        0,2, -1,4, 6,10, -2,8, -3,-4,
        12,14, -5,-6, 16,18, -7,-8, -9,-10,
    ];
    if probabilities.contains(&0) {return Err("Zero VP9 coefficient probability.".into())}
    let mut node=0usize;
    loop {
        let bit=usize::from(decoder.read_bool(probabilities[node/2])?);
        let branch=TREE[node+bit];
        if branch<=0 {return Ok((-branch) as u8)}
        node=branch as usize;
    }
}

/// Decode one bounded 4×4 token stream using caller-selected probabilities.
/// This isolates the specified EOB, zero-token, magnitude and sign ordering;
/// frame-context probability selection and dequantization are separate steps.
pub(crate) fn read_4x4_coefficients(
    decoder:&mut BoolDecoder<'_>,scan:[u8;16],
    more_probabilities:[u8;16],token_probabilities:[[u8;10];16],
)->Result<[i32;16],String> {
    let mut seen=0u16;
    for &position in &scan {
        if position>=16 {return Err("Invalid VP9 4x4 scan position.".into())}
        let mask=1u16<<position;
        if seen&mask!=0 {return Err("Repeated VP9 4x4 scan position.".into())}
        seen|=mask;
    }
    let mut values=[0i32;16];
    let mut check_eob=true;
    for index in 0..16 {
        if check_eob {
            let probability=more_probabilities[index];
            if probability==0 {return Err("Zero VP9 EOB probability.".into())}
            if decoder.read_bool(probability)?==0 {break}
        }
        let token=read_coefficient_token(decoder,token_probabilities[index])?;
        if token==0 {check_eob=false;continue}
        let magnitude=read_coefficient_magnitude(decoder,token)? as i32;
        let sign=decoder.read_bool(128)?;
        values[usize::from(scan[index])]=if sign==0 {magnitude} else {-magnitude};
        check_eob=true;
    }
    Ok(values)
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

fn probability(bits:&mut Bits<'_>)->Result<u8,String> {
    Ok(if bits.take(1)?!=0 {bits.take(8)? as u8} else {255})
}

/// Finish the profile-0 keyframe's uncompressed syntax. The arithmetic
/// header and tiles remain opaque, so this cannot admit codec playback.
pub(crate) fn parse_complete_keyframe_header(data:&[u8])->Result<CompleteKeyframeHeader,String> {
    let frame=parse_keyframe_header(data)?;
    let decode=parse_keyframe_decode_prefix(data)?;
    let mut bits=Bits{data,offset:decode.bits_consumed};
    let segmentation_enabled=bits.take(1)?!=0;
    let mut segmentation_tree_probs=[255u8;7];
    let mut segmentation_pred_probs=[255u8;3];
    let mut segment_features=[[None;4];8];
    if segmentation_enabled {
        if bits.take(1)?!=0 {
            for prob in &mut segmentation_tree_probs {*prob=probability(&mut bits)?;}
            if bits.take(1)?!=0 {
                for prob in &mut segmentation_pred_probs {*prob=probability(&mut bits)?;}
            }
        }
        if bits.take(1)?!=0 {
            bits.take(1)?; // segmentation_abs_or_delta_update
            for segment in &mut segment_features {
                for (index,feature) in segment.iter_mut().enumerate() {
                    if bits.take(1)?!=0 {
                        let width=[8,6,2,0][index];
                        let magnitude=bits.take(width)? as i16;
                        let negative=index<2 && bits.take(1)?!=0;
                        *feature=Some(if negative {-magnitude} else {magnitude});
                    }
                }
            }
        }
    }
    let sb_cols=(usize::from(frame.width)+63)/64;
    let mut min_cols=0usize;
    while (64usize<<min_cols)<sb_cols {min_cols+=1;}
    let mut max_cols=1usize;
    while (sb_cols>>max_cols)>=4 {max_cols+=1;}
    max_cols-=1;
    let mut tile_cols_log2=min_cols;
    while tile_cols_log2<max_cols {
        if bits.take(1)?==0 {break;}
        tile_cols_log2+=1;
    }
    let mut tile_rows_log2=bits.take(1)? as u8;
    if tile_rows_log2!=0 {tile_rows_log2+=bits.take(1)? as u8;}
    let compressed_header_bytes=bits.take(16)? as u16;
    while bits.offset%8!=0 {
        if bits.take(1)?!=0 {return Err("Nonzero VP9 trailing header bit.".into())}
    }
    let compressed_header_offset=bits.offset/8;
    if compressed_header_offset.checked_add(usize::from(compressed_header_bytes))
        .is_none_or(|end|end>data.len()) {
        return Err("VP9 compressed header exceeds packet.".into())
    }
    Ok(CompleteKeyframeHeader{frame,decode,segmentation_enabled,
        segmentation_tree_probs,segmentation_pred_probs,segment_features,
        tile_cols_log2:tile_cols_log2 as u8,tile_rows_log2,
        compressed_header_bytes,compressed_header_offset})
}

/// Original VP9 Boolean arithmetic decoder for the bounded compressed
/// header. Each normalization consumes a real bit; truncated input fails.
pub(crate) struct BoolDecoder<'a> {
    bytes: &'a [u8],
    next_bit: usize,
    range: u16,
    value: u16,
}
impl<'a> BoolDecoder<'a> {
    pub(crate) fn new(bytes:&'a [u8])->Result<Self,String> {
        if bytes.is_empty() {return Err("Empty VP9 Boolean partition.".into())}
        let mut decoder=Self{bytes,next_bit:8,range:255,value:u16::from(bytes[0])};
        if decoder.read_bool(128)?!=0 {
            return Err("Invalid VP9 Boolean partition marker.".into())
        }
        Ok(decoder)
    }
    fn bit(&mut self)->Result<u16,String> {
        if self.next_bit>=self.bytes.len()*8 {
            return Err("Truncated VP9 Boolean partition.".into())
        }
        let result=u16::from((self.bytes[self.next_bit/8]>>(7-self.next_bit%8))&1);
        self.next_bit+=1;
        Ok(result)
    }
    pub(crate) fn read_bool(&mut self,probability:u8)->Result<u8,String> {
        let split=1+((self.range-1)*u16::from(probability)>>8);
        let result=if self.value<split {
            self.range=split;
            0
        } else {
            self.range-=split;
            self.value-=split;
            1
        };
        while self.range<128 {
            let bit=self.bit()?;
            self.range*=2;
            self.value=(self.value<<1)|bit;
        }
        Ok(result)
    }
    pub(crate) fn read_literal(&mut self,count:usize)->Result<u32,String> {
        if count>24 {return Err("VP9 Boolean literal exceeds allowance.".into())}
        let mut value=0u32;
        for _ in 0..count {value=(value<<1)|u32::from(self.read_bool(128)?);}
        Ok(value)
    }
    pub(crate) fn finish(self)->Result<(),String> {
        for index in self.next_bit..self.bytes.len()*8 {
            if (self.bytes[index/8]>>(7-index%8))&1!=0 {
                return Err("Nonzero VP9 Boolean padding.".into())
            }
        }
        Ok(())
    }
}

/// Bind the Boolean decoder to exactly the compressed-header byte range.
pub(crate) fn keyframe_bool_decoder(data:&[u8])
    ->Result<(CompleteKeyframeHeader,BoolDecoder<'_>),String> {
    let header=parse_complete_keyframe_header(data)?;
    let start=header.compressed_header_offset;
    let end=start+usize::from(header.compressed_header_bytes);
    let decoder=BoolDecoder::new(&data[start..end])?;
    Ok((header,decoder))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TransformMode {
    Only4x4,
    Allow8x8,
    Allow16x16,
    Allow32x32,
    Select,
}

/// Read the first arithmetic-coded keyframe syntax element. Lossless frames
/// select 4x4 transforms without consuming a Boolean partition bit.
pub(crate) fn read_transform_mode(decoder:&mut BoolDecoder<'_>,lossless:bool)
    ->Result<TransformMode,String> {
    if lossless {return Ok(TransformMode::Only4x4)}
    Ok(match decoder.read_literal(2)? {
        0=>TransformMode::Only4x4,
        1=>TransformMode::Allow8x8,
        2=>TransformMode::Allow16x16,
        3=>if decoder.read_bool(128)?==0 {
            TransformMode::Allow32x32
        } else {TransformMode::Select},
        _=>return Err("Invalid VP9 transform mode.".into()),
    })
}

pub(crate) fn keyframe_transform_mode(data:&[u8])
    ->Result<(CompleteKeyframeHeader,TransformMode,BoolDecoder<'_>),String> {
    let (header,mut decoder)=keyframe_bool_decoder(data)?;
    let q=header.decode;
    let lossless=q.base_quantizer==0 && q.y_dc_delta==0
        && q.uv_dc_delta==0 && q.uv_ac_delta==0;
    let mode=read_transform_mode(&mut decoder,lossless)?;
    Ok((header,mode,decoder))
}

/// Decode the bounded term-subexponential value used by VP9 probability
/// updates. The final branch can return at most 254.
pub(crate) fn decode_term_subexp(decoder:&mut BoolDecoder<'_>)->Result<u8,String> {
    if decoder.read_bool(128)?==0 {return Ok(decoder.read_literal(4)? as u8)}
    if decoder.read_bool(128)?==0 {return Ok(16+decoder.read_literal(4)? as u8)}
    if decoder.read_bool(128)?==0 {return Ok(32+decoder.read_literal(5)? as u8)}
    let value=decoder.read_literal(7)? as u16;
    let result=if value<65 {value+64}
        else {(value<<1)-1+u16::from(decoder.read_bool(128)?)};
    if result>254 {return Err("VP9 probability update exceeds allowance.".into())}
    Ok(result as u8)
}

/// The published inverse map starts with twenty values spaced by thirteen,
/// then the unused ascending values, with a repeated terminal 253.
fn inverse_probability_map(index:u8)->u16 {
    if index<20 {return 7+13*u16::from(index)}
    let mut remaining=usize::from(index)-20;
    for value in 1..=253u16 {
        if value>=7 && (value-7)%13==0 {continue}
        if remaining==0 {return value}
        remaining-=1;
    }
    253
}

fn recenter_probability(value:u16,center:u16)->u16 {
    if value>2*center {value}
    else if value&1!=0 {center-(value+1)/2}
    else {center+value/2}
}

pub(crate) fn inverse_remap_probability(delta:u8,previous:u8)->Result<u8,String> {
    if previous==0 {return Err("Invalid prior VP9 probability.".into())}
    let value=inverse_probability_map(delta);
    let center=u16::from(previous)-1;
    let updated=if 2*center<=255 {
        1+recenter_probability(value,center)
    } else {
        255-recenter_probability(value,254-center)
    };
    if !(1..=255).contains(&updated) {
        return Err("Invalid remapped VP9 probability.".into())
    }
    Ok(updated as u8)
}

pub(crate) fn read_updated_probability(decoder:&mut BoolDecoder<'_>,previous:u8)
    ->Result<u8,String> {
    if previous==0 {return Err("Invalid prior VP9 probability.".into())}
    if decoder.read_bool(252)?==0 {return Ok(previous)}
    inverse_remap_probability(decode_term_subexp(decoder)?,previous)
}

/// Raw probability deltas preserve the compressed-header syntax until the
/// decoder supplies its reference-context probability tables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KeyframeProbabilityUpdates {
    pub header: CompleteKeyframeHeader,
    pub transform_mode: TransformMode,
    pub transform_deltas: Vec<Option<u8>>,
    pub coefficient_sections: [bool;4],
    pub coefficient_deltas: Vec<Option<u8>>,
    pub skip_deltas: [Option<u8>;3],
}

fn probability_delta(decoder:&mut BoolDecoder<'_>)->Result<Option<u8>,String> {
    if decoder.read_bool(252)?==0 {Ok(None)}
    else {Ok(Some(decode_term_subexp(decoder)?))}
}

/// Parse the remainder of a profile-0 keyframe's compressed header. The
/// fixed loops cap coefficient updates at 1,584 entries. This reads no tile
/// coefficients and cannot produce decoded pixels.
pub(crate) fn parse_keyframe_probability_updates(data:&[u8])
    ->Result<KeyframeProbabilityUpdates,String> {
    let (header,transform_mode,mut decoder)=keyframe_transform_mode(data)?;
    let mut transform_deltas=Vec::new();
    if transform_mode==TransformMode::Select {
        for size in 1..=3 {
            for _context in 0..2 {
                for _node in 0..size {
                    transform_deltas.push(probability_delta(&mut decoder)?);
                }
            }
        }
    }
    let largest_size=match transform_mode {
        TransformMode::Only4x4=>0,
        TransformMode::Allow8x8=>1,
        TransformMode::Allow16x16=>2,
        TransformMode::Allow32x32|TransformMode::Select=>3,
    };
    let mut coefficient_sections=[false;4];
    let mut coefficient_deltas=Vec::new();
    for section in coefficient_sections.iter_mut().take(largest_size+1) {
        *section=decoder.read_bool(128)?!=0;
        if *section {
            for _plane in 0..2 {
                for _reference in 0..2 {
                    for band in 0..6 {
                        let contexts=if band==0 {3} else {6};
                        for _context in 0..contexts {
                            for _node in 0..3 {
                                coefficient_deltas.push(probability_delta(&mut decoder)?);
                            }
                        }
                    }
                }
            }
        }
    }
    let mut skip_deltas=[None;3];
    for delta in &mut skip_deltas {*delta=probability_delta(&mut decoder)?;}
    decoder.finish()?;
    Ok(KeyframeProbabilityUpdates{header,transform_mode,transform_deltas,
        coefficient_sections,coefficient_deltas,skip_deltas})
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
    fn compressed_keyframe(base_q:u32,compressed:&[u8])->Vec<u8> {
        let mut fields=vec![(0,1),(1,1),(2,2),(37,6),(5,3),(0,1),
            (base_q,8),(0,1),(0,1),(0,1)];
        fields.extend([(0,1),(0,1),(0,1),(compressed.len() as u32,16)]);
        let mut bytes=extend(640,360,&fields);
        bytes.extend_from_slice(compressed);
        bytes
    }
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
    #[test]
    fn complete_keyframe_header_bounds_compressed_payload_and_padding() {
        let mut fields=vec![(0,1),(1,1),(2,2),(37,6),(5,3),(0,1),
            (91,8),(0,1),(0,1),(0,1)];
        fields.extend([(0,1),(0,1),(0,1),(3,16)]); // no segmentation, one tile
        let mut bytes=extend(640,360,&fields);
        bytes.extend([0x12,0x34,0x56]);
        let parsed=parse_complete_keyframe_header(&bytes).unwrap();
        assert!(!parsed.segmentation_enabled);
        assert_eq!((parsed.tile_cols_log2,parsed.tile_rows_log2),(0,0));
        assert_eq!((parsed.compressed_header_offset,parsed.compressed_header_bytes),(15,3));
        assert!(parse_complete_keyframe_header(&bytes[..17]).is_err());
        let mut bad=bytes.clone();bad[14]|=1;
        assert!(parse_complete_keyframe_header(&bad).is_err());
        let mut bad=bytes;bad[13]|=0x20;
        assert!(parse_complete_keyframe_header(&bad).is_err());
    }
    #[test]
    fn complete_keyframe_header_reads_segment_probability_and_feature_updates() {
        let mut fields=vec![(0,1),(1,1),(2,2),(37,6),(5,3),(0,1),
            (91,8),(0,1),(0,1),(0,1)];
        fields.extend([(1,1),(1,1)]); // segmentation and map update
        for index in 0..7 {
            if index==0 {fields.extend([(1,1),(200,8)]);} else {fields.push((0,1));}
        }
        fields.push((1,1)); // temporal probability updates
        for _ in 0..3 {fields.push((0,1));}
        fields.extend([(1,1),(1,1)]); // feature update, absolute mode
        for segment in 0..8 {
            for feature in 0..4 {
                if segment==0 && feature==0 {
                    fields.extend([(1,1),(12,8),(1,1)]);
                } else {fields.push((0,1));}
            }
        }
        fields.extend([(0,1),(1,1),(0,1),(1,16)]); // tile cols/rows, header bytes
        let mut bytes=extend(640,360,&fields);
        bytes.push(0x42);
        let parsed=parse_complete_keyframe_header(&bytes).unwrap();
        assert!(parsed.segmentation_enabled);
        assert_eq!(parsed.segmentation_tree_probs[0],200);
        assert_eq!(parsed.segmentation_pred_probs,[255;3]);
        assert_eq!(parsed.segment_features[0][0],Some(-12));
        assert_eq!(parsed.segment_features[7][3],None);
        assert_eq!((parsed.tile_cols_log2,parsed.tile_rows_log2),(0,1));
        assert_eq!(parsed.compressed_header_bytes,1);
    }
    #[test]
    fn bounded_boolean_decoder_reads_marker_literals_and_rejects_short_input() {
        let mut decoder=BoolDecoder::new(&[0x40,0x00]).unwrap();
        assert_eq!(decoder.read_literal(3).unwrap(),4);
        assert_eq!(decoder.read_bool(128).unwrap(),0);
        assert!(decoder.read_literal(25).is_err());
        decoder.finish().unwrap();
        assert!(BoolDecoder::new(&[]).is_err());
        assert!(BoolDecoder::new(&[0x80,0x00]).is_err());
        assert!(BoolDecoder::new(&[0x00]).unwrap().read_bool(128).is_err());
        let mut padded=BoolDecoder::new(&[0x40,0x01]).unwrap();
        assert_eq!(padded.read_literal(3).unwrap(),4);
        assert!(padded.finish().is_err());
    }
    #[test]
    fn boolean_decoder_is_bound_to_compressed_header_length() {
        let mut fields=vec![(0,1),(1,1),(2,2),(37,6),(5,3),(0,1),
            (91,8),(0,1),(0,1),(0,1)];
        fields.extend([(0,1),(0,1),(0,1),(2,16)]);
        let mut bytes=extend(640,360,&fields);
        bytes.extend([0x40,0x00,0xff]); // final byte belongs to tile data
        let (header,mut decoder)=keyframe_bool_decoder(&bytes).unwrap();
        assert_eq!(header.compressed_header_bytes,2);
        assert_eq!(decoder.read_literal(3).unwrap(),4);
        decoder.finish().unwrap();
        // Replace the 16-bit compressed-header size by zero.
        let empty=extend(640,360,&[&fields[..fields.len()-1],&[(0,16)]].concat());
        assert!(keyframe_bool_decoder(&empty).is_err());
    }
    #[test]
    fn compressed_transform_mode_reads_each_literal_and_lossless_default() {
        for (coded,expected) in [
            (0x00,TransformMode::Only4x4),
            (0x20,TransformMode::Allow8x8),
            (0x40,TransformMode::Allow16x16),
            (0x60,TransformMode::Allow32x32),
            (0x70,TransformMode::Select),
        ] {
            let bytes=[coded,0];
            let mut decoder=BoolDecoder::new(&bytes).unwrap();
            assert_eq!(read_transform_mode(&mut decoder,false).unwrap(),expected);
            decoder.finish().unwrap();
        }
        let mut decoder=BoolDecoder::new(&[0x40,0]).unwrap();
        assert_eq!(read_transform_mode(&mut decoder,true).unwrap(),TransformMode::Only4x4);
        assert_eq!(decoder.read_bool(128).unwrap(),1); // lossless consumed no bits
        let mut short=BoolDecoder::new(&[0x40]).unwrap();
        assert!(read_transform_mode(&mut short,false).is_err());
    }
    #[test]
    fn keyframe_transform_mode_uses_uncompressed_quantizer() {
        let mut fields=vec![(0,1),(1,1),(2,2),(37,6),(5,3),(0,1),
            (91,8),(0,1),(0,1),(0,1)];
        fields.extend([(0,1),(0,1),(0,1),(2,16)]);
        let mut bytes=extend(640,360,&fields);
        bytes.extend([0x70,0x00]);
        let (header,mode,decoder)=keyframe_transform_mode(&bytes).unwrap();
        assert_eq!(header.decode.base_quantizer,91);
        assert_eq!(mode,TransformMode::Select);
        decoder.finish().unwrap();
    }
    #[test]
    fn inverse_probability_mapping_matches_published_endpoints() {
        assert_eq!(inverse_probability_map(0),7);
        assert_eq!(inverse_probability_map(19),254);
        assert_eq!(inverse_probability_map(20),1);
        assert_eq!(inverse_probability_map(254),253);
        assert_eq!(inverse_remap_probability(0,128).unwrap(),124);
        assert_eq!(inverse_remap_probability(0,255).unwrap(),248);
        assert_eq!(inverse_remap_probability(254,1).unwrap(),254);
        assert!(inverse_remap_probability(0,0).is_err());
    }
    #[test]
    fn probability_update_reads_sparse_flag_and_bounded_delta() {
        let mut unchanged=BoolDecoder::new(&[0x00,0x00]).unwrap();
        assert_eq!(read_updated_probability(&mut unchanged,128).unwrap(),128);
        unchanged.finish().unwrap();
        let mut updated=BoolDecoder::new(&[0x7e,0x00,0x00]).unwrap();
        assert_eq!(read_updated_probability(&mut updated,128).unwrap(),124);
        updated.finish().unwrap();
        let mut short=BoolDecoder::new(&[0x7e]).unwrap();
        assert!(read_updated_probability(&mut short,128).is_err());
        let mut invalid=BoolDecoder::new(&[0x00,0x00]).unwrap();
        assert!(read_updated_probability(&mut invalid,0).is_err());
    }
    #[test]
    fn keyframe_compressed_header_walks_bounded_update_sections() {
        let plain=compressed_keyframe(91,&[0;8]);
        let parsed=parse_keyframe_probability_updates(&plain).unwrap();
        assert_eq!(parsed.transform_mode,TransformMode::Only4x4);
        assert!(parsed.transform_deltas.is_empty());
        assert_eq!(parsed.coefficient_sections,[false;4]);
        assert!(parsed.coefficient_deltas.is_empty());
        assert_eq!(parsed.skip_deltas,[None;3]);

        let mut selected=[0u8;8];selected[0]=0x70;
        let parsed=parse_keyframe_probability_updates(&compressed_keyframe(91,&selected)).unwrap();
        assert_eq!(parsed.transform_mode,TransformMode::Select);
        assert_eq!(parsed.transform_deltas.len(),12);
        assert_eq!(parsed.coefficient_sections,[false;4]);
        assert_eq!(parsed.skip_deltas,[None;3]);

        let mut enabled=[0u8;64];enabled[0]=0x10;
        let parsed=parse_keyframe_probability_updates(&compressed_keyframe(91,&enabled)).unwrap();
        assert_eq!(parsed.coefficient_sections,[true,false,false,false]);
        assert_eq!(parsed.coefficient_deltas.len(),396);
        assert!(parsed.coefficient_deltas.iter().all(Option::is_none));
        assert!(parse_keyframe_probability_updates(&compressed_keyframe(91,&[0x10,0])).is_err());
        assert!(parse_keyframe_probability_updates(&compressed_keyframe(91,&[0,1])).is_err());
    }
    #[test]
    fn keyframe_tile_ranges_follow_checked_packet_boundaries() {
        let mut single=compressed_keyframe(91,&[0;8]);
        single.extend([0x01,0x02,0x03]);
        let start=single.len()-3;
        assert_eq!(parse_keyframe_tiles(&single).unwrap(),vec![KeyframeTile{
            row:0,col:0,bytes:start..single.len(),
        }]);
        assert!(parse_keyframe_tiles(&single[..start]).is_err());

        // Two tile columns and one tile row. The first has a four-byte
        // big-endian length; the final tile consumes the remaining bytes.
        let fields=[(0,1),(1,1),(2,2),(37,6),(5,3),(0,1),
            (91,8),(0,1),(0,1),(0,1),(0,1),(1,1),(0,1),(8,16)];
        let mut two=extend(640,360,&fields);
        two.extend([0;8]);
        let prefix=two.len();
        two.extend([0,0,0,2,0x11,0x22,0x33]);
        assert_eq!(parse_keyframe_tiles(&two).unwrap(),vec![
            KeyframeTile{row:0,col:0,bytes:prefix+4..prefix+6},
            KeyframeTile{row:0,col:1,bytes:prefix+6..prefix+7},
        ]);
        for end in prefix..prefix+7 {
            assert!(parse_keyframe_tiles(&two[..end]).is_err());
        }
        let mut oversized=two.clone();oversized[prefix+3]=4;
        assert!(parse_keyframe_tiles(&oversized).is_err());
        let mut empty=two;empty[prefix+3]=0;
        assert!(parse_keyframe_tiles(&empty).is_err());
    }
    #[test]
    fn inverse_dct4x4_reconstructs_dc_and_orthogonal_ac_residuals() {
        assert_eq!(inverse_dct4x4([0;16]).unwrap(),[0;16]);
        let mut dc=[0;16];dc[0]=16;
        assert_eq!(inverse_dct4x4(dc).unwrap(),[1;16]);
        dc[0]=64;
        assert_eq!(inverse_dct4x4(dc).unwrap(),[2;16]);

        let mut horizontal=[0;16];horizontal[1]=64;
        let rows=inverse_dct4x4(horizontal).unwrap();
        for row in rows.chunks_exact(4) {assert_eq!(row,&[3,1,-1,-3]);}
        let mut vertical=[0;16];vertical[4]=64;
        let columns=inverse_dct4x4(vertical).unwrap();
        for row in 0..4 {assert_eq!(&columns[row*4..row*4+4],&[[3,1,-1,-3][row];4]);}
    }
    #[test]
    fn inverse_dct4x4_rejects_nonconforming_coefficients_and_intermediates() {
        let mut too_large=[0;16];too_large[0]=32768;
        assert!(inverse_dct4x4(too_large).is_err());
        too_large[0]=i32::MAX;
        assert!(inverse_dct4x4(too_large).is_err());
        too_large[0]=32767;too_large[2]=32767;
        assert!(inverse_dct4x4(too_large).is_err());
    }
    #[test]
    fn reconstructed_dct4x4_applies_separate_dc_ac_quantizers_and_clips_samples() {
        let mut tokens=[0;16];tokens[0]=16;
        assert_eq!(reconstruct_dct4x4(tokens,4,8,[100;16]).unwrap(),[102;16]);
        tokens[0]=-16;
        assert_eq!(reconstruct_dct4x4(tokens,4,8,[1;16]).unwrap(),[0;16]);
        tokens[0]=0;tokens[1]=8;
        let pixels=reconstruct_dct4x4(tokens,4,8,[254;16]).unwrap();
        for row in pixels.chunks_exact(4) {assert_eq!(row,&[255,255,253,251]);}
        assert_eq!(reconstruct_dct4x4([0;16],4,8,[37;16]).unwrap(),[37;16]);
    }
    #[test]
    fn reconstructed_dct4x4_rejects_invalid_quantizers_and_large_tokens() {
        assert!(reconstruct_dct4x4([0;16],0,4,[0;16]).is_err());
        assert!(reconstruct_dct4x4([0;16],4,0,[0;16]).is_err());
        let mut tokens=[0;16];tokens[0]=8192;
        assert!(reconstruct_dct4x4(tokens,4,4,[0;16]).is_err());
        tokens[0]=i32::MAX;
        assert!(reconstruct_dct4x4(tokens,4,4,[0;16]).is_err());
        tokens[0]=0;tokens[15]=8192;
        assert!(reconstruct_dct4x4(tokens,4,4,[0;16]).is_err());
    }
    #[test]
    fn profile_zero_quantizer_tables_select_plane_deltas_and_clip_indices() {
        let mut prefix=KeyframeDecodePrefix {
            frame_context:0,loop_filter_level:0,loop_filter_sharpness:0,
            loop_filter_delta_enabled:false,base_quantizer:91,
            y_dc_delta:-5,uv_dc_delta:7,uv_ac_delta:-100,bits_consumed:0,
        };
        assert_eq!(frame_quantizers_8bit(&prefix,91,0).unwrap(),(78,98));
        assert_eq!(frame_quantizers_8bit(&prefix,91,1).unwrap(),(90,4));
        assert_eq!(frame_quantizers_8bit(&prefix,91,2).unwrap(),(90,4));
        assert_eq!(frame_quantizers_8bit(&prefix,0,0).unwrap(),(4,4));
        assert!(frame_quantizers_8bit(&prefix,91,3).is_err());
        prefix.y_dc_delta=0;prefix.uv_dc_delta=0;prefix.uv_ac_delta=0;
        assert_eq!(frame_quantizers_8bit(&prefix,255,0).unwrap(),(1336,1828));
        assert_eq!(frame_quantizers_8bit(&prefix,255,1).unwrap(),(1336,1828));
    }
    #[test]
    fn frame_quantizer_values_reconstruct_bounded_pixels() {
        let prefix=KeyframeDecodePrefix {
            frame_context:0,loop_filter_level:0,loop_filter_sharpness:0,
            loop_filter_delta_enabled:false,base_quantizer:0,
            y_dc_delta:0,uv_dc_delta:0,uv_ac_delta:0,bits_consumed:0,
        };
        let mut tokens=[0;16];tokens[0]=16;
        assert_eq!(reconstruct_keyframe_dct4x4(tokens,&prefix,0,0,[100;16]).unwrap(),[102;16]);
        assert!(reconstruct_keyframe_dct4x4(tokens,&prefix,0,3,[100;16]).is_err());
    }
    #[test]
    fn intra4x4_dc_vertical_and_horizontal_predict_from_valid_edges() {
        let above=[10,20,30,40];let left=[50,60,70,80];
        assert_eq!(predict_intra4x4(Intra4x4Mode::Dc,Some(above),Some(left),Some(25)).unwrap(),[45;16]);
        assert_eq!(predict_intra4x4(Intra4x4Mode::Dc,Some(above),None,None).unwrap(),[25;16]);
        assert_eq!(predict_intra4x4(Intra4x4Mode::Dc,None,Some(left),None).unwrap(),[65;16]);
        assert_eq!(predict_intra4x4(Intra4x4Mode::Dc,None,None,None).unwrap(),[128;16]);
        let vertical=predict_intra4x4(Intra4x4Mode::Vertical,Some(above),None,None).unwrap();
        for row in vertical.chunks_exact(4) {assert_eq!(row,&above);}
        let horizontal=predict_intra4x4(Intra4x4Mode::Horizontal,None,Some(left),None).unwrap();
        for row in 0..4 {assert_eq!(&horizontal[row*4..row*4+4],&[left[row];4]);}
        assert_eq!(predict_intra4x4(Intra4x4Mode::Vertical,None,None,None).unwrap(),[127;16]);
        assert_eq!(predict_intra4x4(Intra4x4Mode::Horizontal,None,None,None).unwrap(),[129;16]);
    }
    #[test]
    fn intra4x4_true_motion_clips_and_combines_with_residual() {
        let above=[0,255,0,255];let left=[0,255,255,0];
        let predicted=predict_intra4x4(Intra4x4Mode::TrueMotion,Some(above),Some(left),Some(128)).unwrap();
        assert_eq!(&predicted[..4],&[0,127,0,127]);
        assert_eq!(&predicted[4..8],&[127,255,127,255]);
        assert!(predict_intra4x4(Intra4x4Mode::TrueMotion,Some(above),Some(left),None).is_err());
        assert!(predict_intra4x4(Intra4x4Mode::Dc,Some(above),Some(left),None).is_ok());
        let prefix=KeyframeDecodePrefix {
            frame_context:0,loop_filter_level:0,loop_filter_sharpness:0,
            loop_filter_delta_enabled:false,base_quantizer:0,
            y_dc_delta:0,uv_dc_delta:0,uv_ac_delta:0,bits_consumed:0,
        };
        let mut tokens=[0;16];tokens[0]=16;
        assert_eq!(reconstruct_intra_dct4x4(tokens,&prefix,0,0,Intra4x4Mode::Dc,
            None,None,None).unwrap(),[130;16]);
    }
    #[test]
    fn directional_intra4x4_modes_match_specified_neighbor_vectors() {
        let above=[10,20,30,40];let right=[50,60,70,80];
        let left=[90,100,110,120];let corner=Some(15);
        let predict=|mode|predict_intra4x4_with_above_right(
            mode,Some(above),Some(right),Some(left),corner).unwrap();
        let d45=predict(Intra4x4Mode::D45);
        assert_eq!((d45[0],d45[3],d45[15]),(20,50,80));
        let d63=predict(Intra4x4Mode::D63);
        assert_eq!((d63[0],d63[4],d63[15]),(15,20,60));
        let d207=predict(Intra4x4Mode::D207);
        assert_eq!((d207[0],d207[1],d207[2],d207[3],d207[9]),
            (95,100,105,110,118));
        let d117=predict(Intra4x4Mode::D117);
        assert_eq!((d117[0],d117[3],d117[4],d117[9],d117[13]),
            (13,35,33,13,33));
        let d135=predict(Intra4x4Mode::D135);
        assert_eq!((d135[0],d135[1],d135[4],d135[5],d135[15]),
            (33,14,74,33,33));
        let d153=predict(Intra4x4Mode::D153);
        assert_eq!((d153[0],d153[1],d153[2],d153[4],d153[5],d153[6],d153[15]),
            (53,33,14,95,74,53,100));
    }
    #[test]
    fn directional_intra4x4_repeats_edge_and_rejects_missing_neighbors() {
        let above=[10,20,30,40];let left=[90,100,110,120];
        let edge=predict_intra4x4(Intra4x4Mode::D45,Some(above),Some(left),Some(15)).unwrap();
        assert_eq!(edge[15],40);
        assert!(predict_intra4x4_with_above_right(Intra4x4Mode::D45,None,
            Some([50,60,70,80]),Some(left),None).is_err());
        for mode in [Intra4x4Mode::D117,Intra4x4Mode::D135,Intra4x4Mode::D153] {
            assert!(predict_intra4x4(mode,Some(above),Some(left),None).is_err());
            assert!(predict_intra4x4(mode,None,None,None).is_ok());
        }
        let prefix=KeyframeDecodePrefix {
            frame_context:0,loop_filter_level:0,loop_filter_sharpness:0,
            loop_filter_delta_enabled:false,base_quantizer:0,
            y_dc_delta:0,uv_dc_delta:0,uv_ac_delta:0,bits_consumed:0,
        };
        let pixels=reconstruct_intra_dct4x4_with_above_right([0;16],&prefix,0,0,
            Intra4x4Mode::D45,Some(above),Some([50,60,70,80]),Some(left),Some(15)).unwrap();
        assert_eq!((pixels[0],pixels[15]),(20,80));
    }
    #[test]
    fn coefficient_categories_decode_specified_magnitude_endpoints() {
        for token in 1..=4 {
            let mut decoder=BoolDecoder::new(&[0]).unwrap();
            assert_eq!(read_coefficient_magnitude(&mut decoder,token).unwrap(),u32::from(token));
        }
        for (token,minimum,maximum) in [
            (5,5,6),(6,7,10),(7,11,18),(8,19,34),(9,35,66),(10,67,16450),
        ] {
            let mut zeros=BoolDecoder::new(&[0;32]).unwrap();
            assert_eq!(read_coefficient_magnitude(&mut zeros,token).unwrap(),minimum);
            let mut high=[0xff;32];high[0]=0x7f;
            let mut ones=BoolDecoder::new(&high).unwrap();
            assert_eq!(read_coefficient_magnitude(&mut ones,token).unwrap(),maximum);
        }
    }
    #[test]
    fn coefficient_category_rejects_invalid_and_truncated_input() {
        let mut decoder=BoolDecoder::new(&[0;4]).unwrap();
        assert!(read_coefficient_magnitude(&mut decoder,0).is_err());
        assert!(read_coefficient_magnitude(&mut decoder,11).is_err());
        let mut short=BoolDecoder::new(&[0]).unwrap();
        assert!(read_coefficient_magnitude(&mut short,10).is_err());
    }
    #[test]
    fn coefficient_token_tree_follows_specified_branches() {
        for (first_byte,expected) in [
            (0x00,0),(0x40,1),(0x60,2),(0x68,3),
            (0x6c,4),(0x70,5),(0x74,6),(0x78,7),
            (0x7a,8),(0x7c,9),(0x7e,10),
        ] {
            let encoded=[first_byte,0,0];
            let mut decoder=BoolDecoder::new(&encoded).unwrap();
            assert_eq!(read_coefficient_token(&mut decoder,[128;10]).unwrap(),expected);
        }
        let mut decoder=BoolDecoder::new(&[0;3]).unwrap();
        assert!(read_coefficient_token(&mut decoder,[0;10]).is_err());
    }
    #[test]
    fn coefficient_scan_decodes_eob_zero_and_signed_value() {
        let more=[128;16];let tokens=[[128;10];16];
        let mut empty=BoolDecoder::new(&[0;3]).unwrap();
        assert_eq!(read_4x4_coefficients(&mut empty,DEFAULT_SCAN_4X4,more,tokens).unwrap(),[0;16]);
        // Marker 0; more 1; ONE_TOKEN path 10; sign 0; EOB 0.
        let mut dc=BoolDecoder::new(&[0x60,0]).unwrap();
        let values=read_4x4_coefficients(&mut dc,DEFAULT_SCAN_4X4,more,tokens).unwrap();
        assert_eq!(values[0],1);
        assert_eq!(values.iter().filter(|&&value|value!=0).count(),1);
        // Marker 0; more 1; ZERO_TOKEN 0; ONE_TOKEN path 10; sign 1; EOB 0.
        let mut second=BoolDecoder::new(&[0x54,0]).unwrap();
        let values=read_4x4_coefficients(&mut second,DEFAULT_SCAN_4X4,more,tokens).unwrap();
        assert_eq!(values[4],-1);
        assert_eq!(values.iter().filter(|&&value|value!=0).count(),1);
        for scan in [ROW_SCAN_4X4,COL_SCAN_4X4] {
            let mut decoder=BoolDecoder::new(&[0x54,0]).unwrap();
            let values=read_4x4_coefficients(&mut decoder,scan,more,tokens).unwrap();
            assert_eq!(values[scan[1] as usize],-1);
        }
    }
    #[test]
    fn coefficient_scan_rejects_invalid_scan_or_truncated_partition() {
        let mut duplicate=DEFAULT_SCAN_4X4;duplicate[15]=0;
        let mut decoder=BoolDecoder::new(&[0;3]).unwrap();
        assert!(read_4x4_coefficients(&mut decoder,duplicate,[128;16],[[128;10];16]).is_err());
        let mut invalid=DEFAULT_SCAN_4X4;invalid[15]=16;
        assert!(read_4x4_coefficients(&mut decoder,invalid,[128;16],[[128;10];16]).is_err());
        assert!(read_4x4_coefficients(&mut decoder,DEFAULT_SCAN_4X4,[0;16],[[128;10];16]).is_err());
        let mut short=BoolDecoder::new(&[0x7f]).unwrap();
        assert!(read_4x4_coefficients(&mut short,DEFAULT_SCAN_4X4,[128;16],[[128;10];16]).is_err());
    }
}
