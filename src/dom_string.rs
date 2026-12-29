//! Native DOMString storage. Raw UTF-16 is authoritative when unpaired units
//! exist; the scalar projection is only for existing display consumers.
//! DOM getters/copies/joins use code_units, never that display projection.
use std::fmt;
use std::ops::Deref;

#[derive(Debug,Default)]
pub(crate) struct DomString {
    projection:String,
    units:Option<Vec<u16>>,
}
pub(crate) enum Units<'a> {
    Scalar(std::str::EncodeUtf16<'a>),
    Raw(std::iter::Copied<std::slice::Iter<'a,u16>>),
}
/// A borrowed DOMString boundary, including unpaired Web IDL code units.
#[derive(Clone,Copy)]
pub(crate) enum DomStringRef<'a>{Scalar(&'a str),Raw(&'a [u16])}
impl<'a> DomStringRef<'a>{
    pub(crate) fn split_colon(self)->(Option<Self>,Self){match self{Self::Scalar(s)=>s.split_once(':').map_or((None,self),|(p,l)|(Some(Self::Scalar(p)),Self::Scalar(l))),Self::Raw(u)=>u.iter().position(|&n|n==0x3a).map_or((None,self),|at|(Some(Self::Raw(&u[..at])),Self::Raw(&u[at+1..])))}}
    pub(crate) fn is_empty(self)->bool{match self{Self::Scalar(s)=>s.is_empty(),Self::Raw(u)=>u.is_empty()}}
    pub(crate) fn same_units(self, other: DomStringRef<'_>) -> bool {
        match (self, other) {
            (Self::Scalar(a), DomStringRef::Scalar(b)) => a == b,
            (Self::Raw(a), DomStringRef::Raw(b)) => a == b,
            _ => self.code_units().eq(other.code_units()),
        }
    }
    pub(crate) fn equals(self,text:&str)->bool{self.same_units(DomStringRef::Scalar(text))}
    pub(crate) fn code_units(self)->Units<'a>{match self{Self::Scalar(s)=>Units::Scalar(s.encode_utf16()),Self::Raw(u)=>Units::Raw(u.iter().copied())}}
    pub(crate) fn logical_bytes(self)->usize{match self{Self::Scalar(s)=>s.len(),Self::Raw(u)=>u.len()*2}}
    pub(crate) fn copy_bytes(self)->Result<usize,String>{match self{Self::Scalar(s)=>Ok(s.len()),Self::Raw(u)=>{let(p,raw)=DomString::projected_size(u)?;p.checked_add(if raw{u.len().checked_mul(2).ok_or("DOMString view copy overflow.")?}else{0}).ok_or("DOMString view copy overflow.".into())}}}
    pub(crate) fn try_owned(self)->Result<DomString,String>{match self{Self::Scalar(s)=>{let mut text=String::new();text.try_reserve_exact(s.len()).map_err(|_|"Cannot reserve copied DOMString view.")?;text.push_str(s);Ok(text.into())},Self::Raw(u)=>DomString::from_units(u,usize::MAX)}}
}
/// Borrow exact nonempty tokens separated by Infra ASCII whitespace.
/// A display projection must never supply class or token identity.
pub(crate) fn ascii_whitespace_tokens(value:DomStringRef<'_>)->impl Iterator<Item=DomStringRef<'_>> {
    let (text,units)=match value {DomStringRef::Scalar(text)=>(text,&[][..]),DomStringRef::Raw(units)=>("",units)};
    let scalar=text.split(|ch|matches!(ch,' '| '\t'|'\n'|'\r'|'\u{c}')).map(DomStringRef::Scalar);
    let raw=units.split(|unit|matches!(unit,0x09|0x0a|0x0c|0x0d|0x20)).map(DomStringRef::Raw);
    scalar.chain(raw).filter(|token|!token.is_empty())
}

impl Iterator for Units<'_> {
    type Item=u16;
    fn next(&mut self)->Option<u16>{match self {Self::Scalar(i)=>i.next(),Self::Raw(i)=>i.next()}}
    fn size_hint(&self)->(usize,Option<usize>){match self {Self::Scalar(i)=>i.size_hint(),Self::Raw(i)=>i.size_hint()}}
}
impl DomString {
    /// Normalize CRLF and CR in place, preserving exact unpaired UTF-16 units.
    pub(crate) fn normalize_newlines(&mut self){
        fn compact<T:Copy+PartialEq+From<u8>>(values:&mut Vec<T>){
            let(mut write,mut cr)=(0,false);
            for read in 0..values.len(){let unit=values[read];if cr&&unit==T::from(10){cr=false;continue;}cr=unit==T::from(13);values[write]=if cr{T::from(10)}else{unit};write+=1;}
            values.truncate(write);
        }
        let mut bytes=std::mem::take(&mut self.projection).into_bytes();compact(&mut bytes);
        self.projection=String::from_utf8(bytes).expect("ASCII newline normalization preserves UTF-8");
        if let Some(units)=self.units.as_mut(){compact(units);}
    }

    pub(crate) fn view(&self)->DomStringRef<'_>{match self.raw_units(){Some(u)=>DomStringRef::Raw(u),None=>DomStringRef::Scalar(&self.projection)}}
    pub(crate) fn new()->Self{Self::default()}
    pub(crate) fn make_ascii_lowercase(&mut self){self.projection.make_ascii_lowercase();if let Some(units)=&mut self.units{for unit in units{if (0x41..=0x5a).contains(unit){*unit+=0x20;}}}}
    pub(crate) fn ascii_lowercase_copy(&self)->Result<Self,String>{let mut text=self.try_clone()?;text.make_ascii_lowercase();Ok(text)}
    pub(crate) fn into_parts(self)->(String,Option<Vec<u16>>){(self.projection,self.units)}
    pub(crate) fn storage_bound(logical_bytes:usize)->Result<usize,String>{
        // One UTF-16 unit owns two bytes and needs at most three UTF-8
        // projection bytes; a valid surrogate pair uses fewer per unit.
        let raw=(logical_bytes/2).checked_mul(std::mem::size_of::<u16>()+3).ok_or("DOMString representation bound overflow.")?;
        Ok(raw.max(logical_bytes))
    }
    pub(crate) fn code_units(&self)->Units<'_>{
        match &self.units {Some(units)=>Units::Raw(units.iter().copied()),None=>Units::Scalar(self.projection.encode_utf16())}
    }
    pub(crate) fn raw_units(&self)->Option<&[u16]>{self.units.as_deref()}
    pub(crate) fn scalar(&self)->Result<&str,String>{
        if self.units.is_some(){Err("This scalar-only consumer cannot yet process unpaired native DOMString code units.".into())}
        else{Ok(&self.projection)}
    }
    pub(crate) fn render_projection(&self)->&str{&self.projection}
    /// Compatibility view for existing scalar display fixtures/consumers.
    /// Native DOM values must use code_units or raw_units instead.
    pub(crate) fn as_str(&self)->&str{self.render_projection()}
    pub(crate) fn append_parser_scalar(&mut self,text:&str)->Result<(),String>{
        if self.units.is_some(){return Err("Scalar parser append cannot replace stored DOMString code units.".into());}
        self.projection.try_reserve(text.len()).map_err(|_|"Cannot reserve parser character data.")?;
        self.projection.push_str(text);Ok(())
    }
    pub(crate) fn capacity(&self)->usize{self.projection.capacity()+self.units.as_ref().map_or(0,|u|u.capacity()*2)}
    pub(crate) fn used_bytes(&self)->usize{self.projection.len()+self.units.as_ref().map_or(0,|u|u.len()*2)}
    pub(crate) fn logical_bytes(&self)->usize{self.units.as_ref().map_or(self.projection.len(),|u|u.len()*2)}
    pub(crate) fn utf16_len(&self)->usize{self.units.as_ref().map_or_else(||self.projection.encode_utf16().count(),Vec::len)}
    pub(crate) fn encode_utf16(&self)->Units<'_>{self.code_units()}
    pub(crate) fn projected_size(units:&[u16])->Result<(usize,bool),String>{
        let mut bytes=0usize;let mut unpaired=false;
        for item in char::decode_utf16(units.iter().copied()) {
            let count=match item {Ok(ch)=>ch.len_utf8(),Err(_)=>{unpaired=true;3}};
            bytes=bytes.checked_add(count).ok_or("DOMString scalar-projection size overflow.")?;
        }
        Ok((bytes,unpaired))
    }
    pub(crate) fn from_units(units:&[u16],available:usize)->Result<Self,String>{
        let (bytes,unpaired)=Self::projected_size(units)?;
        let retained=bytes.checked_add(if unpaired {units.len().checked_mul(2).ok_or("DOMString code-unit storage overflow.")?}else{0})
            .filter(|&n|n<=available).ok_or("DOMString retained projection/code-unit allowance exhausted.")?;
        let mut projection=String::new();projection.try_reserve_exact(bytes).map_err(|_|"Cannot reserve DOMString scalar projection.")?;
        projection.extend(char::decode_utf16(units.iter().copied()).map(|item|item.unwrap_or(char::REPLACEMENT_CHARACTER)));
        let raw=if unpaired {
            let mut raw=Vec::new();raw.try_reserve_exact(units.len()).map_err(|_|"Cannot reserve native DOMString code units.")?;
            raw.extend_from_slice(units);Some(raw)
        }else{None};
        let result=Self {projection,units:raw};
        if result.capacity()>available||result.capacity()<retained{return Err("DOMString returned allocation exceeds its admitted storage.".into());}
        Ok(result)
    }
    pub(crate) fn try_clone(&self)->Result<Self,String>{
        if let Some(units)=&self.units {return Self::from_units(units,self.capacity());}
        let mut text=String::new();text.try_reserve_exact(self.projection.len()).map_err(|_|"Cannot reserve copied DOMString.")?;
        text.push_str(&self.projection);Ok(Self::from(text))
    }
    pub(crate) fn concat_size(parts:&[&Self])->Result<(usize,usize),String>{
        let scalar=parts.iter().try_fold(0usize,|n,p|n.checked_add(p.projection.len()).ok_or("DOMString concatenation size overflow."))?;
        if parts.iter().all(|part|part.units.is_none()){return Ok((scalar,scalar));}
        let count=parts.iter().try_fold(0usize,|n,p|n.checked_add(p.utf16_len()).ok_or("DOMString joined code-unit size overflow."))?;
        let mut bytes=0usize;let mut unpaired=false;
        for item in char::decode_utf16(parts.iter().flat_map(|part|part.code_units())) {
            let length=match item {Ok(ch)=>ch.len_utf8(),Err(_)=>{unpaired=true;3}};
            bytes=bytes.checked_add(length).ok_or("DOMString joined projection size overflow.")?;
        }
        if unpaired {
            let raw=count.checked_mul(2).ok_or("DOMString joined payload size overflow.")?;
            Ok((raw,bytes.checked_add(raw).ok_or("DOMString joined owned size overflow.")?))
        }else{Ok((bytes,bytes))}
    }
    pub(crate) fn concat_copy_work(parts:&[&Self])->Result<usize,String>{
        let bytes=Self::concat_size(parts)?.1;
        if parts.iter().all(|part|part.units.is_none()){return Ok(bytes);}
        let units=parts.iter().try_fold(0usize,|n,p|n.checked_add(p.utf16_len()).ok_or("DOMString joined scratch overflow."))?;
        bytes.checked_add(units.checked_mul(2).ok_or("DOMString joined scratch byte overflow.")?).ok_or("DOMString joined copy work overflow.".into())
    }
    pub(crate) fn concat(parts:&[&Self],available:usize)->Result<Self,String>{
        Self::concat_with_scratch(parts,available,usize::MAX)
    }
    pub(crate) fn concat_with_scratch(parts:&[&Self],available:usize,scratch:usize)->Result<Self,String>{
        if Self::concat_size(parts)?.1>available{return Err("DOMString concatenation retained allowance exhausted.".into());}
        if parts.iter().all(|part|part.units.is_none()) {
            let bytes=parts.iter().try_fold(0usize,|n,p|n.checked_add(p.projection.len()).ok_or("DOMString concatenation overflow."))?;
            if bytes>available{return Err("DOMString concatenation allowance exhausted.".into());}
            let mut text=String::new();text.try_reserve_exact(bytes).map_err(|_|"Cannot reserve joined DOMString.")?;
            for part in parts {text.push_str(&part.projection);}
            if text.capacity()>available{return Err("Joined DOMString returned allocation exceeds allowance.".into());}
            return Ok(Self::from(text));
        }
        let length=parts.iter().try_fold(0usize,|n,p|n.checked_add(p.utf16_len()).ok_or("DOMString joined code-unit count overflow."))?;
        if length.checked_mul(2).is_none_or(|bytes|bytes>scratch){return Err("DOMString joined scratch allowance exhausted.".into());}
        let mut units=Vec::new();units.try_reserve_exact(length).map_err(|_|"Cannot reserve joined DOMString code units.")?;
        if units.capacity().checked_mul(2).is_none_or(|bytes|bytes>scratch){return Err("DOMString joined scratch allocation exceeds allowance.".into());}
        for part in parts {units.extend(part.code_units());}
        Self::from_units(&units,available)
    }
}
impl From<String> for DomString {fn from(projection:String)->Self{Self {projection,units:None}}}
impl From<&str> for DomString {fn from(text:&str)->Self{Self::from(text.to_owned())}}
/// Its code units cross. The text for the screen follows from them.
impl crate::wire::Wire for DomString {
    fn write(&self, out: &mut crate::wire::Output) { self.code_units().collect::<Vec<u16>>().write(out); }
    fn read(input: &mut crate::wire::Input<'_>) -> Result<Self, crate::wire::Broken> {
        Self::from_units(&Vec::<u16>::read(input)?, usize::MAX).map_err(|_| crate::wire::Broken::Value)
    }
    #[cfg(test)]
    fn any(pick: &mut crate::wire::Pick) -> Self {
        let units: &[u16] = [&[][..], &[0x61, 0xe4], &[0xd83d, 0xde00], &[0x61, 0xd800]][pick.below(4)];
        Self::from_units(units, usize::MAX).unwrap()
    }
}
impl Deref for DomString {type Target=str;fn deref(&self)->&str{self.render_projection()}}
impl fmt::Display for DomString {fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{self.render_projection().fmt(f)}}
impl PartialEq for DomString {fn eq(&self,other:&Self)->bool{self.view().same_units(other.view())}}
impl Eq for DomString {}
impl Ord for DomString{fn cmp(&self,other:&Self)->std::cmp::Ordering{self.code_units().cmp(other.code_units())}}
impl PartialOrd for DomString{fn partial_cmp(&self,other:&Self)->Option<std::cmp::Ordering>{Some(self.cmp(other))}}
impl PartialEq<str> for DomString {fn eq(&self,other:&str)->bool{self.view().equals(other)}}
impl PartialEq<&str> for DomString {fn eq(&self,other:&&str)->bool{self==*other}}
impl PartialEq<String> for DomString {fn eq(&self,other:&String)->bool{self==other.as_str()}}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_dom_string_shared_equality_checks_exact_scalar_and_raw_units() {
        let text = DomStringRef::Scalar("a😀");
        let same = DomStringRef::Raw(&[0x61, 0xd83d, 0xde00]);
        assert!(text.same_units(same) && same.same_units(text));
        assert!(same.same_units(DomStringRef::Raw(&[0x61, 0xd83d, 0xde00])));
        assert!(!DomStringRef::Raw(&[0xd800]).equals("\u{fffd}"));
        assert!(!DomStringRef::Scalar("é").equals("e\u{301}"));
        assert!(!DomStringRef::Scalar("A").equals("a"));
    }
    #[test]
    fn native_dom_string_preserves_isolates_and_refuses_scalar_projection_as_data(){
        let text=DomString::from_units(&[0xd800,0x41,0xdfff],32).unwrap();
        assert_eq!(text.code_units().collect::<Vec<_>>(),[0xd800,0x41,0xdfff]);
        assert!(text.scalar().is_err());assert_eq!(text.render_projection(),"\u{fffd}A\u{fffd}");
        assert_ne!(text,"\u{fffd}A\u{fffd}");
        assert_eq!(text.try_clone().unwrap(),text);
    }
    #[test]
    fn native_dom_string_join_can_pair_units_without_losing_the_source_values(){
        let a=DomString::from_units(&[0xd83d],8).unwrap();let b=DomString::from_units(&[0xde00],8).unwrap();
        let joined=DomString::concat(&[&a,&b],4).unwrap();
        assert_eq!(joined,"😀");assert!(joined.raw_units().is_none());
        assert_eq!(a.raw_units(),Some(&[0xd83d][..]));assert_eq!(b.raw_units(),Some(&[0xde00][..]));
    }
    #[test]
    fn native_dom_string_exact_owned_storage_and_refusal_are_distinct_from_copy_length(){
        assert!(DomString::from_units(&[0xd800],4).is_err());
        let text=DomString::from_units(&[0xd800],5).unwrap();
        assert_eq!(text.capacity(),5);assert_eq!(text.used_bytes(),5);assert_eq!(text.logical_bytes(),2);
        let mut scalar=String::with_capacity(64);scalar.push('x');
        let scalar=DomString::from(scalar);assert_eq!(scalar.capacity(),64);assert_eq!(scalar.try_clone().unwrap().capacity(),1);
    }
    #[test]
    fn newline_normalization_preserves_raw_units_and_owned_capacity(){
        let units=[0xd800,13,10,13,13,10,0,0xdfff,10];let mut text=DomString::from_units(&units,100).unwrap();let capacity=text.capacity();text.normalize_newlines();assert_eq!(text.raw_units().unwrap(),&[0xd800,10,10,10,0,0xdfff,10]);assert_eq!(text.as_str(),"\u{fffd}\n\n\n\0\u{fffd}\n");assert_eq!(text.capacity(),capacity);text.normalize_newlines();assert_eq!(text.capacity(),capacity);
        let mut scalar=DomString::from("a\r\nb\rc\n\r\r\n\0\u{1f431}".to_string());let capacity=scalar.capacity();scalar.normalize_newlines();assert_eq!(scalar.as_str(),"a\nb\nc\n\n\n\0\u{1f431}");assert!(scalar.raw_units().is_none());assert_eq!(scalar.capacity(),capacity);
    }

}
