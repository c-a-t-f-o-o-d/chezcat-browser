//! Comment boundaries shared by selectors and stylesheet structure.

pub(super) fn end(bytes: &[u8], position: usize) -> Option<usize> {
    if !bytes.get(position..)?.starts_with(b"/*") {
        return None;
    }
    let mut at = position + 2;
    while let Some(&byte) = bytes.get(at) {
        if byte == b'*' && bytes.get(at + 1) == Some(&b'/') {
            return Some(at + 2);
        }
        at += 1;
    }
    Some(bytes.len())
}

pub(super) fn skip(bytes: &[u8], position: &mut usize) -> bool {
    let start = *position;
    while let Some(end) = end(bytes, *position) {
        *position = end;
    }
    *position != start
}
