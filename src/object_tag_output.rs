//! Original checked Object tag assembly over borrowed ECMAScript code units.
use super::{Fault, Runtime, Value, WorkKind};

#[derive(Clone)]
enum Units<'a> {
    Scalar(std::str::EncodeUtf16<'a>),
    Raw(std::iter::Copied<std::slice::Iter<'a,u16>>),
}
impl Iterator for Units<'_> {
    type Item=u16;
    fn next(&mut self)->Option<u16> {
        match self { Self::Scalar(i)=>i.next(), Self::Raw(i)=>i.next() }
    }
}
impl Runtime {
    pub(super) fn object_tag_output(&mut self,tag:&Value)->Result<Value,Fault> {
        let units=match tag {
            Value::String(text)=>Units::Scalar(text.encode_utf16()),
            Value::StringUnits(units)=>Units::Raw(units.iter().copied()),
            _=>unreachable!("selected Object tag must be a string"),
        };
        self.work_as(tag.bytes(),WorkKind::CharacterScan)?;
        let count=tag.string_length().expect("selected tag").checked_add(9).ok_or_else(||self.string_limit_fault())?;
        let scan=count.checked_mul(2).ok_or_else(||self.string_limit_fault())?;
        // Capture the tag once, then check final bytes, temporary retained
        // workspace and copy work before reserving the exact output backing.
        // The shared builder refunds only its own allocation on both paths.
        self.string_units_output("[object ".encode_utf16().chain(units).chain([0x005d]),count,scan,"Object tag formatting")
    }
}
