//! Original CSS Syntax byte selection. @charset is an exact initial byte
//! signature, distinct from HTML meta and classic-script response selection.
use crate::text_codec::{self, Encoding};

#[path = "script_xhr_mime.rs"]
mod mime;

pub(crate) fn environment(doc: &crate::html::Document, node: usize) -> Encoding {
    doc.dom_attr(node,"charset").and_then(|value|value.scalar().ok()).and_then(Encoding::label)
        .or_else(|| crate::css::links::link(doc,node)?.charset.as_deref().and_then(Encoding::label)).unwrap_or(doc.encoding)
}

fn declaration(bytes: &[u8]) -> Option<Encoding> {
    let prefix=&bytes[..bytes.len().min(1024)];
    let tail=prefix.strip_prefix(b"@charset \"")?;
    let end=tail.iter().position(|&byte|byte==b'"')?;
    if tail.get(end+1)!=Some(&b';') || !tail[..end].is_ascii() { return None; }
    let encoding=Encoding::label(std::str::from_utf8(&tail[..end]).ok()?)?;
    Some(if matches!(encoding,Encoding::UTF16LE|Encoding::UTF16BE){Encoding::UTF8}else{encoding})
}

pub(crate) fn decode(
    bytes: &[u8], content_type: &str, environment: Option<Encoding>, limit: usize,
    check: &dyn Fn() -> Result<(),String>,
) -> Result<String,String> {
    check()?;
    text_codec::decode(bytes,Encoding::of_stylesheet(bytes,content_type,environment)?,limit,check)
}

impl Encoding {
    /// The encoding of a sheet, which is also the fallback for the sheets that
    /// it imports.
    pub(crate) fn of_stylesheet(bytes: &[u8], content_type: &str, environment: Option<Encoding>) -> Result<Self,String> {
        if let Some(bom)=Self::bom(bytes) { return Ok(bom); }
        Ok(mime::parse(content_type)?.as_ref().and_then(|mime|mime.charset()).and_then(Self::label)
            .or_else(||declaration(bytes)).or(environment).unwrap_or(Self::UTF8))
    }
}

#[cfg(test)]
#[path = "stylesheet_encoding_tests.rs"]
mod tests;
