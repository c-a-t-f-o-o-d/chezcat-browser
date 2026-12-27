//! Multipart POST for admitted native form controls without scripting.
//! https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#multipart-form-data-encoding-algorithm
//! https://www.rfc-editor.org/rfc/rfc7578#section-4
use super::{visit_crlf_normalized, Document, FormEntryValue, Forms};
use crate::form_multipart_boundary::{escaped_parameter_byte, MultipartBoundary, FIELD_HEADER};

const REQUEST_LIMIT: &str = "Encoded multipart form values exceed this browser's request limit.";

struct Output {
    length: usize,
    body: Option<Vec<u8>>,
}

impl Output {
    fn append(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.length = self.length.checked_add(bytes.len())
            .filter(|&length| length <= super::limits().body)
            .ok_or(REQUEST_LIMIT)?;
        if let Some(body) = &mut self.body {
            if self.length > body.capacity() {
                return Err("Multipart encoding exceeded its measured body size.".into());
            }
            body.extend_from_slice(bytes);
        }
        Ok(())
    }

    fn delimiter(&mut self, boundary: MultipartBoundary, suffix: &[u8]) -> Result<(), String> {
        self.append(b"--")?;
        self.append(boundary.as_bytes())?;
        self.append(suffix)
    }

    fn scalar(&mut self, ch: char, escape: bool) -> Result<(), String> {
        let mut utf8 = [0; 4];
        let bytes = ch.encode_utf8(&mut utf8).as_bytes();
        if escape {
            if let [byte] = bytes {
                if let Some(escaped) = escaped_parameter_byte(*byte) {
                    return self.append(escaped);
                }
            }
        }
        self.append(bytes)
    }

    fn field(&mut self, boundary: MultipartBoundary, name: &str, value: FormEntryValue<'_>) -> Result<bool, String> {
        self.delimiter(boundary, FIELD_HEADER)?;
        visit_crlf_normalized(name.chars(), &mut || Ok(()), &mut |ch| self.scalar(ch, true))?;
        self.append(b"\"\r\n\r\n")?;
        let start = self.length;
        value.with_chars(|chars| visit_crlf_normalized(chars, &mut || Ok(()), &mut |ch| self.scalar(ch, false)))?;
        let collides = self.body.as_ref().is_some_and(|body| {
            let payload = &body[start..];
            (0..payload.len()).any(|at| boundary.starts_delimiter_at(payload, at))
        });
        self.append(b"\r\n")?;
        Ok(collides)
    }
}

impl Forms {
    pub(super) fn native_multipart_body(
        &self,
        doc: &Document,
        owner: usize,
        submitter: Option<usize>,
        mut fill_entropy: impl FnMut(&mut [u8; 16]) -> Result<(), String>,
    ) -> Result<(Vec<u8>, MultipartBoundary), String> {
        let order = self.submission_order(doc)?;
        let encode = |out: &mut Output, boundary| {
            let mut collides = false;
            self.visit_successful_controls(doc, owner, submitter, order.iter().copied(), |name, value| {
                collides |= out.field(boundary, name, value)?;
                Ok(())
            })?;
            out.delimiter(boundary, b"--\r\n")?;
            Ok::<bool, String>(collides)
        };

        // All controls and framing must fit before using entropy or allocating the body.
        let mut measure = Output { length: 0, body: None };
        encode(&mut measure, MultipartBoundary::from_entropy([0; 16]))?;
        let mut body = Vec::new();
        body.try_reserve_exact(measure.length).map_err(|_| "Could not reserve multipart form body bytes.")?;

        // Retrying always rewrites into the same bounded buffer.
        for _ in 0..4 {
            let mut entropy = [0; 16];
            fill_entropy(&mut entropy)?;
            let boundary = MultipartBoundary::from_entropy(entropy);
            let mut output = Output { length: 0, body: Some(body) };
            let collides = encode(&mut output, boundary)?;
            body = output.body.expect("multipart emission has a body");
            if body.len() != measure.length {
                return Err("Multipart encoding did not match its measured body size.".into());
            }
            if !collides {
                return Ok((body, boundary));
            }
            body.clear();
        }
        Err("Could not generate an unambiguous multipart form boundary.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owner(doc: &Document) -> usize {
        (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("f")).unwrap()
    }

    #[test]
    fn native_multipart_retries_a_boundary_collision() {
        let first = MultipartBoundary::from_entropy([0; 16]);
        let doc = crate::html::parse(&format!(
            "<form id=f><textarea name=q>start\n--{}tail</textarea></form>", first.as_str()
        ));
        let forms = Forms::new(&doc);
        let mut draws = 0;
        let (body, boundary) = forms.native_multipart_body(&doc, owner(&doc), None, |bytes| {
            bytes.fill(draws);
            draws += 1;
            Ok(())
        }).unwrap();
        assert_eq!(draws, 2);
        assert_ne!(boundary, first);
        let expected = format!(
            "--{0}\r\nContent-Disposition: form-data; name=\"q\"\r\n\r\n\
             start\r\n--{1}tail\r\n--{0}--\r\n", boundary.as_str(), first.as_str()
        );
        assert_eq!(body, expected.as_bytes());
    }

    #[test]
    fn native_multipart_refuses_framing_overflow_and_host_files_before_entropy() {
        let _small = crate::forms::limits::small();
        let full = "x".repeat(super::super::MAX_VALUE_UNITS);
        let last = "x".repeat(4000);
        let html = format!(
            "<form id=f>{}<input name=q value='{last}'></form>",
            format!("<input name=q value='{full}'>").repeat(31)
        );
        let doc = crate::html::parse(&html);
        let forms = Forms::new(&doc);
        assert!(!forms.limited, "Fixture must fit native control storage");
        let error = forms.native_multipart_body(&doc, owner(&doc), None, |_| {
            panic!("Oversized forms must not request boundary entropy")
        }).unwrap_err();
        assert_eq!(error, REQUEST_LIMIT);

        let doc = crate::html::parse("<form id=f><input type=file name=local></form>");
        let forms = Forms::new(&doc);
        let error = forms.native_multipart_body(&doc, owner(&doc), None, |_| {
            panic!("Unsupported file selection must not request boundary entropy")
        }).unwrap_err();
        assert!(error.contains("not implemented"), "{error}");
    }
}
