//! Original scanner boundary and cancellation checks for native comment data.
use super::tokenizer::{Token, Tokenizer};
use super::RAW_TEXT_CHECK_BYTES;

/// Read one comment and return its data with the input left after it.
fn comment<'a>(source: &'a str, check: Option<&dyn Fn() -> Result<(), String>>) -> Result<(std::borrow::Cow<'a, str>, String), String> {
    let mut tokenizer = Tokenizer::new();
    let Token::Comment(data) = tokenizer.next(source, true, false, check)? else { panic!("expected a comment") };
    let mut rest = String::new();
    while let Token::Characters(text) = tokenizer.next(source, true, false, None)? { rest.push_str(&text); }
    Ok((data, rest))
}

#[test]
fn comment_scan_closing_delimiters_cross_chunks_without_losing_literal_data() {
    for closing in ["-->", "--!>"] {
        for overlap in 0..=closing.len() {
            let length = RAW_TEXT_CHECK_BYTES - overlap;
            let prefix = "雪🙂>literal<!";
            let data = format!("{prefix}{}", "x".repeat(length - prefix.len()));
            let source = format!("<!--{data}{closing}tail");
            let (actual, rest) = comment(&source, None).unwrap();
            assert_eq!(actual, data, "{closing:?}, overlap {overlap}");
            assert_eq!(rest, "tail");
            assert_eq!(actual.as_ptr(), source[4..].as_ptr());
        }
    }
    let data = format!("{}雪🙂>literal", "x".repeat(RAW_TEXT_CHECK_BYTES - 2));
    let source = format!("<!--{data}-->tail");
    let (actual, rest) = comment(&source, None).unwrap();
    assert_eq!(actual, data);
    assert_eq!(rest, "tail");
}

#[test]
fn comment_scan_eof_keeps_only_committed_data_and_bogus_comments_keep_punctuation() {
    for (source, expected) in [
        ("", ""), ("-", ""), ("--", ""), ("--!", ""),
        ("雪<", "雪<"), ("雪<!--", "雪<!"),
        ("雪--!-", "雪--!"), ("雪--!x", "雪--!x"),
        ("雪----", "雪--"),
    ] {
        assert_eq!(comment(&format!("<!--{source}"), None).unwrap(), (expected.into(), String::new()), "{source:?}");
        let open = if source.is_empty() { "<!" } else { "</" };
        assert_eq!(comment(&format!("{open}{source}"), None).unwrap(), (source.into(), String::new()), "{source:?}");
    }
    for (source, expected) in [("<!>tail", ""), ("</--!>tail", "--!"), ("<!雪'quoted>tail", "雪'quoted")] {
        assert_eq!(comment(source, None).unwrap(), (expected.into(), "tail".into()));
    }
}

#[test]
fn comment_scan_long_normal_and_bogus_data_can_cancel_and_retry() {
    let data = "雪".repeat(RAW_TEXT_CHECK_BYTES);
    for bogus in [false, true] {
        let source = format!("{}{data}-->tail", if bogus { "<!" } else { "<!--" });
        let calls = std::cell::Cell::new(0);
        let check = || {
            calls.set(calls.get() + 1);
            if calls.get() == 2 { Err("cancel comment scan".into()) } else { Ok(()) }
        };
        assert_eq!(comment(&source, Some(&check)).unwrap_err(), "cancel comment scan");
        assert_eq!(calls.get(), 2);
        let (actual, rest) = comment(&source, None).unwrap();
        let expected = if bogus { format!("{data}--") } else { data.clone() };
        assert_eq!(actual, expected);
        assert_eq!(rest, "tail");
    }
}

#[test]
fn comment_scan_copy_refuses_while_replacing_nulls_then_recovers_exact_unicode() {
    let prefix = "x".repeat(RAW_TEXT_CHECK_BYTES - 2);
    let source = format!("<!--{prefix}雪\0🙂{}&amp;<!-literal-->", "é\0".repeat(RAW_TEXT_CHECK_BYTES));
    let checks = |stop: usize| {
        let calls = std::cell::Cell::new(0);
        let check = || {
            calls.set(calls.get() + 1);
            if calls.get() == stop { Err("cancel comment copy".into()) } else { Ok(()) }
        };
        (comment(&source, Some(&check)).map(|_| ()), calls.get())
    };
    let (complete, polls) = checks(usize::MAX);
    assert!(complete.is_ok() && polls > 6);
    for stop in [2, polls / 2, polls] {
        assert_eq!(checks(stop), (Err("cancel comment copy".to_owned()), stop));
    }
    let expected = format!("{prefix}雪\u{fffd}🙂{}&amp;<!-literal", "é\u{fffd}".repeat(RAW_TEXT_CHECK_BYTES));
    assert_eq!(comment(&source, None).unwrap(), (expected.into(), String::new()));
    assert_eq!(comment("<!---->", None).unwrap(), ("".into(), String::new()));
}
