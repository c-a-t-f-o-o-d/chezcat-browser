//! Token, error and split-input cases for the HTML tokenizer.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::html) enum Seen {
    Characters(String),
    Tag { name: String, closing: bool, self_closing: bool, attrs: Vec<(String, String)> },
    Comment(String),
    Doctype { name: Option<String>, public: Option<String>, system: Option<String>, force_quirks: bool },
    Instruction(String, String),
}

/// Read `source` in pieces that end at the given offsets. Adjacent characters
/// are joined because a pause may divide them.
pub(in crate::html) fn read(source: &str, state: State, last_start: &str, foreign: bool, pauses: &[usize], errors: bool)
    -> Result<(Vec<Seen>, Vec<ParseError>), String>
{
    let mut tokenizer = Tokenizer::new();
    tokenizer.set_state(state);
    tokenizer.set_last_start_tag(last_start);
    if errors { tokenizer.record_errors(); }
    let mut seen: Vec<Seen> = Vec::new();
    let (mut start, mut pauses) = (0, pauses.iter().copied());
    let mut end = pauses.next();
    loop {
        let input = &source[start..end.unwrap_or(source.len())];
        let token = match tokenizer.next(input, end.is_none(), foreign, None)? {
            Token::End => break,
            Token::Suspended(consumed) => {
                if end.is_none() { return Err("The tokenizer paused at the end of the stream.".into()); }
                start += consumed;
                end = pauses.next();
                continue;
            }
            Token::Characters(text) => {
                if let Some(Seen::Characters(before)) = seen.last_mut() { before.push_str(&text); continue; }
                Seen::Characters(text.into_owned())
            }
            Token::Comment(text) => Seen::Comment(text.into_owned()),
            Token::Instruction { target, data } => Seen::Instruction(target, data),
            Token::Doctype(token) => Seen::Doctype { name: token.name, public: token.public, system: token.system, force_quirks: token.force_quirks },
            Token::Tag(tag) => Seen::Tag { name: tag.name, closing: tag.closing, self_closing: tag.self_closing, attrs: tag.attrs },
        };
        seen.push(token);
    }
    Ok((seen, tokenizer.errors().to_vec()))
}

fn show(tokens: &[Seen]) -> String {
    let part = |value: &Option<String>| value.as_ref().map_or("missing".to_owned(), |value| format!("{value:?}"));
    tokens.iter().map(|token| match token {
        Seen::Characters(text) => format!("{text:?}"),
        Seen::Tag { name, closing, self_closing, attrs } => format!("<{}{name}{}{}>", if *closing { "/" } else { "" },
            attrs.iter().map(|(name, value)| format!(" {name}={value:?}")).collect::<String>(), if *self_closing { " /" } else { "" }),
        Seen::Comment(text) => format!("comment {text:?}"),
        Seen::Doctype { name, public, system, force_quirks } => format!("doctype {} {} {}{}", part(name), part(public), part(system),
            if *force_quirks { " quirks" } else { "" }),
        Seen::Instruction(target, data) => format!("instruction {target:?} {data:?}"),
    }).collect::<Vec<_>>().join(" | ")
}

fn coded(errors: &[ParseError]) -> String {
    errors.iter().map(|error| format!("{}@{}", error.code, error.offset)).collect::<Vec<_>>().join(" ")
}

/// Compare one reading with its expected tokens and errors, then repeat it
/// with a pause at each boundary, with every pause at once and without errors.
fn witness(state: State, source: &str, tokens: &str, errors: &str) {
    let whole = read(source, state, "title", false, &[], true).unwrap();
    assert_eq!((show(&whole.0).as_str(), coded(&whole.1).as_str()), (tokens, errors), "{state:?} {source:?}");
    let every: Vec<_> = source.char_indices().map(|(at, _)| at).skip(1).collect();
    for &at in &every {
        assert_eq!(read(source, state, "title", false, &[at], true).unwrap(), whole, "{state:?} {source:?} paused at {at}");
    }
    assert_eq!(read(source, state, "title", false, &every, true).unwrap(), whole, "{state:?} {source:?} in single characters");
    assert_eq!(read(source, state, "title", false, &[], false).unwrap(), (whole.0, Vec::new()), "{state:?} {source:?} without errors");
}

#[test]
fn text_states_treat_markup_references_nulls_and_ends_by_their_own_rules() {
    use State::*;
    witness(Data, "a&amp;b\0<i>", "\"a&b\\0\" | <i>", "unexpected-null-character@7");
    witness(Rcdata, "a&amp;b\0<i></i>", "\"a&b\u{fffd}<i></i>\"", "unexpected-null-character@7");
    witness(Rawtext, "a&amp;b\0<i></i>", "\"a&amp;b\u{fffd}<i></i>\"", "unexpected-null-character@7");
    witness(Script, "a&amp;b\0<i></i>", "\"a&amp;b\u{fffd}<i></i>\"", "unexpected-null-character@7");
    witness(Plaintext, "a&amp;\0</title><!--", "\"a&amp;\u{fffd}</title><!--\"", "unexpected-null-character@6");
    for state in [Data, Rcdata, Rawtext, Script, Plaintext] { witness(state, "", "", ""); }
    witness(Cdata, "a&amp;\0<b>]]>c&lt;", "\"a&amp;\\0<b>c<\"", "");
    witness(Cdata, "]a]]b]]]>c", "\"]a]]b]c\"", "");
    for source in ["", "a", "a]", "a]]"] {
        witness(Cdata, source, &if source.is_empty() { String::new() } else { format!("{source:?}") }, &format!("eof-in-cdata@{}", source.len()));
    }
}

#[test]
fn matching_end_tags_leave_text_states_and_other_names_stay_literal() {
    use State::*;
    for state in [Rcdata, Rawtext, Script] {
        for (source, tokens, errors) in [
            ("a</title>b", "\"a\" | </title> | \"b\"", ""),
            ("a</TiTlE >b", "\"a\" | </title> | \"b\"", ""),
            ("a</title/>b", "\"a\" | </title /> | \"b\"", "end-tag-with-trailing-solidus@9"),
            ("a</title\nx=1>b", "\"a\" | </title x=\"1\"> | \"b\"", "end-tag-with-attributes@12"),
            ("a</title ", "\"a\"", "eof-in-tag@9"),
            ("a</title/", "\"a\"", "eof-in-tag@9"),
            ("a</title", "\"a</title\"", ""),
            ("a</titles>", "\"a</titles>\"", ""),
            ("a</titl>", "\"a</titl>\"", ""),
            ("a</title\u{b}>", "\"a</title\\u{b}>\"", "control-character-in-input-stream@8"),
            ("a</é>", "\"a</é>\"", ""), ("a</", "\"a</\"", ""), ("a<", "\"a<\"", ""), ("<<</title>", "\"<<\" | </title>", ""),
        ] { witness(state, source, tokens, errors); }
        // Without an earlier start tag no end tag is appropriate.
        let tokens = read("</title></>", state, "", false, &[], true).unwrap();
        assert_eq!((show(&tokens.0), tokens.1), ("\"</title></>\"".into(), Vec::new()));
    }
}

#[test]
fn script_comment_states_hide_end_tags_only_after_a_nested_script() {
    let script = |source: &str, tokens: &str, errors: &str| {
        let every: Vec<_> = source.char_indices().map(|(at, _)| at).skip(1).collect();
        for pauses in [&[][..], &every] {
            let seen = read(source, State::Script, "script", false, pauses, true).unwrap();
            assert_eq!((show(&seen.0).as_str(), coded(&seen.1).as_str()), (tokens, errors), "{source:?}");
        }
    };
    let end = "eof-in-script-html-comment-like-text";
    for body in ["<!-a", "<!a", "<!--a-->b", "<!---->b", "<!--a--->b", "<!--<b></b>-->", "<!--<script>a</script>b-->",
        "<!--<script>-->", "<!--<script>--a-->", "<!--<script>-a--->", "<!--<script><b></b></script>-->", "<!--<scripts>a-->",
        "<!--<script/a</script/>-->", "<!--<script\na</script\n>-->", "<!--<SCRIPT>a</Script>-->"] {
        script(&format!("{body}</script>"), &format!("{body:?} | </script>"), "");
    }
    script("<!--a</script>", "\"<!--a\" | </script>", "");
    script("<!--<script>a</scripts></script></script>", "\"<!--<script>a</scripts></script>\" | </script>", "");
    for body in ["<!--", "<!--a", "<!--a-", "<!--a--", "<!--a--b", "<!--<script>", "<!--<script>a-", "<!--<script>a--", "<!--<script>a--b"] {
        script(body, &format!("{body:?}"), &format!("{end}@{}", body.len()));
    }
    for body in ["<!--<", "<!--</", "<!--</s", "<!--<s", "<!--<script><", "<!--<script></", "<!--<script></s"] {
        script(body, &format!("{body:?}"), &format!("{end}@{}", body.len()));
    }
    for (body, at) in [("<!--\0a-->", 4), ("<!--a-\0-->", 6), ("<!--a--\0-->", 7), ("<!--<script>\0-->", 12),
        ("<!--<script>-\0-->", 13), ("<!--<script>--\0-->", 14)] {
        script(body, &format!("{:?}", body.replace('\0', "\u{fffd}")), &format!("unexpected-null-character@{at}"));
    }
}

#[test]
fn tag_and_attribute_states_keep_data_and_report_each_recovery() {
    let data = |source: &str, tokens: &str, errors: &str| witness(State::Data, source, tokens, errors);
    data("<A-é\n>", "<a-é>", "");
    data("<a\0b>", "<a\u{fffd}b>", "unexpected-null-character@2");
    data("a</>b", "\"ab\"", "missing-end-tag-name@3");
    data("a<1>", "\"a<1>\"", "invalid-first-character-of-tag-name@2");
    data("a</1>b", "\"a\" | comment \"1\" | \"b\"", "invalid-first-character-of-tag-name@3");
    data("a<", "\"a<\"", "eof-before-tag-name@2");
    data("a</", "\"a</\"", "eof-before-tag-name@3");
    for source in ["<a", "<a ", "<a b", "<a b ", "<a b=", "<a b='", "<a b=\"", "<a b=c", "<a b='c'", "<a/", "</a", "<a b='&amp;"] {
        data(source, "", &format!("eof-in-tag@{}", source.len()));
    }
    data("<a B=1 c='2'\td=\"3\" e/>", "<a b=\"1\" c=\"2\" d=\"3\" e=\"\" />", "");
    data("<a b = c  =d ==1>", "<a b=\"c\" =d=\"=1\">", "unexpected-equals-sign-before-attribute-name@10 unexpected-character-in-unquoted-attribute-value@14");
    data("<a ==1>", "<a ==\"1\">", "unexpected-equals-sign-before-attribute-name@3");
    data("<a b\0='\0' c=\"\0\" d=\0>", "<a b\u{fffd}=\"\u{fffd}\" c=\"\u{fffd}\" d=\"\u{fffd}\">",
        "unexpected-null-character@4 unexpected-null-character@7 unexpected-null-character@13 unexpected-null-character@18");
    data("<a \"='1' b'c d<e>", "<a \"=\"1\" b'c=\"\" d<e=\"\">",
        "unexpected-character-in-attribute-name@3 unexpected-character-in-attribute-name@10 unexpected-character-in-attribute-name@14");
    data("<a b=c\"d'e<f=g`h>", "<a b=\"c\\\"d'e<f=g`h\">", "unexpected-character-in-unquoted-attribute-value@6 \
unexpected-character-in-unquoted-attribute-value@8 unexpected-character-in-unquoted-attribute-value@10 \
unexpected-character-in-unquoted-attribute-value@12 unexpected-character-in-unquoted-attribute-value@14");
    data("<a b=>", "<a b=\"\">", "missing-attribute-value@5");
    data("<a b='1'c>", "<a b=\"1\" c=\"\">", "missing-whitespace-between-attributes@8");
    data("<a / b='1'/c>", "<a b=\"1\" c=\"\">", "unexpected-solidus-in-tag@4 unexpected-solidus-in-tag@11");
    data("<a B=1 b=2 c=3 C>", "<a b=\"1\" c=\"3\">", "duplicate-attribute@8 duplicate-attribute@16");
    data("</a b/>", "</a b=\"\" />", "end-tag-with-attributes@6 end-tag-with-trailing-solidus@6");
}

#[test]
fn comment_states_close_early_nest_and_end_with_the_input() {
    let data = |source: &str, text: &str, errors: &str| witness(State::Data, &format!("{source}>z"), &format!("comment {text:?} | \"z\""), errors);
    data("<!--a--", "a", "");
    data("<!----", "", "");
    data("<!--", "", "abrupt-closing-of-empty-comment@4");
    data("<!---", "", "abrupt-closing-of-empty-comment@5");
    data("<!---a--", "-a", "");
    data("<!--a--!", "a", "incorrectly-closed-comment@8");
    data("<!--a--!-b--!c--d----", "a--!-b--!c--d--", "");
    data("<!--a<b<<!c<!-d<!---", "a<b<<!c<!-d<!-", "nested-comment@19");
    data("<!--a<!--", "a<!", "");
    data("<!--a<!--b--", "a<!--b", "nested-comment@9");
    data("<!--a\0--", "a\u{fffd}", "unexpected-null-character@5");
    data("<!a\0b", "a\u{fffd}b", "incorrectly-opened-comment@2 unexpected-null-character@3");
    data("<!-a", "-a", "incorrectly-opened-comment@2");
    data("<!DOCTYP", "DOCTYP", "incorrectly-opened-comment@2");
    data("<![CDATA[a]]", "[CDATA[a]]", "cdata-in-html-content@8");
    data("<![cdata[a]]", "[cdata[a]]", "incorrectly-opened-comment@2");
    for (source, text) in [("<!--", ""), ("<!---", ""), ("<!----", ""), ("<!--a", "a"), ("<!--a-", "a"), ("<!--a--", "a"),
        ("<!--a--!", "a"), ("<!--a<", "a<"), ("<!--a<!", "a<!"), ("<!--a<!-", "a<!"), ("<!--a<!--", "a<!")] {
        witness(State::Data, source, &format!("comment {text:?}"), &format!("eof-in-comment@{}", source.len()));
    }
    for source in ["<!", "<!-", "<!d", "<![CDAT"] {
        witness(State::Data, source, &format!("comment {:?}", &source[2..]), "incorrectly-opened-comment@2");
    }
}

#[test]
fn foreign_content_opens_cdata_sections_whose_nulls_stay_for_the_tree_builder() {
    let source = "a<![CDATA[<b>&amp;\0]]]>c";
    let every: Vec<_> = (1..source.len()).collect();
    for pauses in [&[][..], &every] {
        let seen = read(source, State::Data, "", true, pauses, true).unwrap();
        assert_eq!((show(&seen.0).as_str(), seen.1.len()), ("\"a<b>&amp;\\0]c\"", 0));
    }
}

#[test]
fn doctype_states_keep_missing_parts_and_select_quirks() {
    let data = |source: &str, token: &str, errors: &str| witness(State::Data, source, &format!("doctype {token}"), errors);
    data("<!DOCTYPE html>", "\"html\" missing missing", "");
    data("<!doctypeHTML >", "\"html\" missing missing", "missing-whitespace-before-doctype-name@9");
    data("<!doctype \0A\0>", "\"\u{fffd}a\u{fffd}\" missing missing", "unexpected-null-character@10 unexpected-null-character@12");
    data("<!doctype>", "missing missing missing quirks", "missing-doctype-name@9");
    data("<!doctype >", "missing missing missing quirks", "missing-doctype-name@10");
    data("<!doctype a b\0c>", "\"a\" missing missing quirks", "invalid-character-sequence-after-doctype-name@12 unexpected-null-character@13");
    data("<!doctype a PUBLIC \"p\" 's' >", "\"a\" \"p\" \"s\"", "");
    data("<!doctype a public'p\0'\"s\0\"x>", "\"a\" \"p\u{fffd}\" \"s\u{fffd}\"", "missing-whitespace-after-doctype-public-keyword@18 \
unexpected-null-character@20 missing-whitespace-between-doctype-public-and-system-identifiers@22 unexpected-null-character@24 \
unexpected-character-after-doctype-system-identifier@26");
    data("<!doctype a public 'p'>", "\"a\" \"p\" missing", "");
    data("<!doctype a public 'p' >", "\"a\" \"p\" missing", "");
    data("<!doctype a public 'p' x>", "\"a\" \"p\" missing quirks", "missing-quote-before-doctype-system-identifier@23");
    data("<!doctype a public 'p'x>", "\"a\" \"p\" missing quirks", "missing-quote-before-doctype-system-identifier@22");
    data("<!doctype a public>", "\"a\" missing missing quirks", "missing-doctype-public-identifier@18");
    data("<!doctype a public >", "\"a\" missing missing quirks", "missing-doctype-public-identifier@19");
    data("<!doctype a publicx>", "\"a\" missing missing quirks", "missing-quote-before-doctype-public-identifier@18");
    data("<!doctype a public x>", "\"a\" missing missing quirks", "missing-quote-before-doctype-public-identifier@19");
    data("<!doctype a public 'p>", "\"a\" \"p\" missing quirks", "abrupt-doctype-public-identifier@21");
    data("<!doctype a SYSTEM 's'>", "\"a\" missing \"s\"", "");
    data("<!doctype a system\"s\">", "\"a\" missing \"s\"", "missing-whitespace-after-doctype-system-keyword@18");
    data("<!doctype a system>", "\"a\" missing missing quirks", "missing-doctype-system-identifier@18");
    data("<!doctype a system >", "\"a\" missing missing quirks", "missing-doctype-system-identifier@19");
    data("<!doctype a systemx>", "\"a\" missing missing quirks", "missing-quote-before-doctype-system-identifier@18");
    data("<!doctype a system x>", "\"a\" missing missing quirks", "missing-quote-before-doctype-system-identifier@19");
    data("<!doctype a system \"s>", "\"a\" missing \"s\" quirks", "abrupt-doctype-system-identifier@21");
    for (source, token) in [("<!doctype", "missing missing missing"), ("<!doctype ", "missing missing missing"), ("<!doctype a", "\"a\" missing missing"),
        ("<!doctype a ", "\"a\" missing missing"), ("<!doctype a public", "\"a\" missing missing"), ("<!doctype a public ", "\"a\" missing missing"),
        ("<!doctype a public 'p", "\"a\" \"p\" missing"), ("<!doctype a public 'p'", "\"a\" \"p\" missing"), ("<!doctype a public 'p' ", "\"a\" \"p\" missing"),
        ("<!doctype a system", "\"a\" missing missing"), ("<!doctype a system ", "\"a\" missing missing"), ("<!doctype a system \"s", "\"a\" missing \"s\""),
        ("<!doctype a system \"s\"", "\"a\" missing \"s\"")] {
        data(source, &format!("{token} quirks"), &format!("eof-in-doctype@{}", source.len()));
    }
    data("<!doctype a system 's' x", "\"a\" missing \"s\"", "unexpected-character-after-doctype-system-identifier@23");
    data("<!doctype a publi", "\"a\" missing missing quirks", "invalid-character-sequence-after-doctype-name@12");
}

#[test]
fn processing_instruction_states_validate_targets_and_drop_unfinished_tokens() {
    let data = |source: &str, tokens: &str, errors: &str| witness(State::Data, source, tokens, errors);
    data("<?a-_9>z", "instruction \"a-_9\" \"\" | \"z\"", "");
    data("<?_b \n c d? e??>", "instruction \"_b\" \"c d? e?\"", "");
    data("<?a?>", "instruction \"a\" \"\"", "");
    data("<?a \0>", "instruction \"a\" \"\\0\"", "");
    data("<?1 a>", "comment \"?1 a\"", "invalid-first-character-of-processing-instruction-target@2");
    data("<?>", "comment \"?\"", "invalid-first-character-of-processing-instruction-target@2");
    data("<?a:b>", "comment \"?a:b\"", "invalid-processing-instruction-target@3");
    data("<?XML v>", "comment \"?XML v\"", "disallowed-processing-instruction-target@5");
    data("<?xml-StyleSheet?>", "comment \"?xml-StyleSheet?\"", "disallowed-processing-instruction-target@16");
    for source in ["z<?", "z<?a", "z<?a ", "z<?a b", "z<?a b?"] {
        data(source, "\"z\"", &format!("eof-in-processing-instruction@{}", source.len()));
    }
}

#[test]
fn character_reference_states_choose_the_longest_name_and_report_repairs() {
    use State::*;
    let missing = "missing-semicolon-after-character-reference";
    for (state, open, close, attribute) in [(Data, "", "", false), (Rcdata, "", "", false),
        (Data, "<a b='", "'>", true), (Data, "<a b=\"", "\">", true), (Data, "<a b=", ">", true)] {
        let case = |source: &str, text: &str, errors: &[(&str, usize)]| {
            let tokens = if attribute { format!("<a b={text:?}>") } else { format!("{text:?}") };
            let errors: Vec<_> = errors.iter().map(|(code, at)| format!("{code}@{}", at + open.len())).collect();
            witness(state, &format!("{open}{source}{close}"), &tokens, &errors.join(" "));
        };
        case("&amp;", "&", &[]);
        case("&notin;x", "∉x", &[]);
        case("&NotEqualTilde;", "≂\u{338}", &[]);
        case("&Afr;", "𝔄", &[]);
        case("&;&&-", "&;&&-", &[]);
        case("&nope;", "&nope;", &[("unknown-named-character-reference", 5)]);
        case("&nope", "&nope", &[]);
        case("&amp", "&", &[(missing, 4)]);
        case("&amp-", "&-", &[(missing, 4)]);
        if attribute {
            case("&notit;", "&notit;", &[]);
            case("&amp1", "&amp1", &[]);
        } else {
            case("&notit;", "¬it;", &[(missing, 4)]);
            case("&amp=", "&=", &[(missing, 4)]);
        }
        case("&#65;&#x42;&#X4a;", "ABJ", &[]);
        case("&#65z", "Az", &[(missing, 4)]);
        case("&#x41z", "Az", &[(missing, 5)]);
        case("&#;", "&#;", &[("absence-of-digits-in-numeric-character-reference", 2)]);
        case("&#x;&#Xg", "&#x;&#Xg", &[("absence-of-digits-in-numeric-character-reference", 3), ("absence-of-digits-in-numeric-character-reference", 7)]);
        case("&#0;", "\u{fffd}", &[("null-character-reference", 4)]);
        case("&#99999999999999999999;", "\u{fffd}", &[("character-reference-outside-unicode-range", 23)]);
        case("&#x110000;", "\u{fffd}", &[("character-reference-outside-unicode-range", 10)]);
        case("&#xD800;", "\u{fffd}", &[("surrogate-character-reference", 8)]);
        case("&#xFFFF;", "\u{ffff}", &[("noncharacter-character-reference", 8)]);
        case("&#x80;&#x81;&#127;", "€\u{81}\u{7f}", &[("control-character-reference", 6), ("control-character-reference", 12), ("control-character-reference", 18)]);
        case("&#13;&#9;&#12;", "\r\t\u{c}", &[("control-character-reference", 5)]);
        // A replacement is data. It never starts another reference or tag.
        case("&amp;lt;&lt;b", "&lt;<b", &[]);
        case("&#0z", "\u{fffd}z", &[(missing, 3), ("null-character-reference", 3)]);
    }
    for state in [Rawtext, Script, Plaintext] { witness(state, "&amp;&#65;", "\"&amp;&#65;\"", ""); }
}

#[test]
fn newlines_normalize_once_and_offsets_keep_naming_the_source() {
    use State::*;
    for state in [Data, Rcdata, Rawtext, Script, Plaintext, Cdata] {
        let end = if state == Cdata { "]]>" } else { "" };
        witness(state, &format!("a\r\nb\rc\nd\r\r\n\n{end}"), "\"a\\nb\\nc\\nd\\n\\n\\n\"", "");
    }
    witness(Data, "a\r\n\0\r\u{1}", "\"a\\n\\0\\n\\u{1}\"", "unexpected-null-character@3 control-character-in-input-stream@5");
    witness(Data, "<a\r\nb='1\r\n2'\rc>", "<a b=\"1\\n2\" c=\"\">", "");
    witness(Data, "<!--a\r\n--\r-->", "comment \"a\\n--\\n\"", "");
    witness(Data, "<!doctype\r\na\rpublic\r\n'p\rq'\r>", "doctype \"a\" \"p\\nq\" missing", "");
    witness(Data, "<?a\r\nb\rc?>", "instruction \"a\" \"b\\nc\"", "");
    witness(Rcdata, "a\r</title\r\n>", "\"a\\n\" | </title>", "");
    witness(Data, "&#13;\r\n&#10;", "\"\\r\\n\\n\"", "control-character-reference@5");
}

#[test]
fn input_errors_are_reported_once_before_the_error_of_their_state() {
    witness(State::Data, "\u{fdd0}\u{7f}\u{85}\u{1fffe}", "\"\u{fdd0}\\u{7f}\\u{85}\u{1fffe}\"".replace('\u{fdd0}', "\\u{fdd0}").replace('\u{1fffe}', "\\u{1fffe}").as_str(),
        "noncharacter-in-input-stream@0 control-character-in-input-stream@3 control-character-in-input-stream@4 noncharacter-in-input-stream@6");
    witness(State::Data, "<\u{1}", "\"<\\u{1}\"", "control-character-in-input-stream@1 invalid-first-character-of-tag-name@1");
    witness(State::Data, "<a b=\u{1}>", "<a b=\"\\u{1}\">", "control-character-in-input-stream@5");
}

#[test]
fn every_state_pauses_and_resumes_inside_its_construct() {
    let mut paused = std::collections::BTreeSet::new();
    for (state, last, source) in [
        (State::Data, "", "a&abcdefghijklmnopqrstuvwxyzabcdefghij;&amp;&#1;&#x1;<b c d='&amp;' e=\"f\" g=h /><!---a<!--b--!c--></b><!zz><?e f?g><!doctype h public 'i' \"j\" k><![CDATA[a]]>"),
        (State::Data, "", "<!doctype a system \"b\"  ><!doctype a public \"b\" 'c'>"),
        (State::Rcdata, "a", "b</a>"), (State::Rawtext, "a", "b</a>"), (State::Plaintext, "", "ab"),
        (State::Script, "script", "a<!--a-b<script>c-d--e</script>--f</script>"),
        (State::Cdata, "", "a]]b]]>"),
    ] {
        let mut tokenizer = Tokenizer::new();
        tokenizer.set_state(state);
        tokenizer.set_last_start_tag(last);
        let mut start = 0;
        for end in 1..=source.len() {
            loop {
                match tokenizer.next(&source[start..end], false, true, None).unwrap() {
                    Token::Suspended(consumed) => { start += consumed; break; }
                    Token::End => panic!("an unfinished stream ended"),
                    _ => {}
                }
            }
            paused.insert(format!("{:?}", tokenizer.state));
        }
        while !matches!(tokenizer.next(&source[start..], true, true, None).unwrap(), Token::End) {}
    }
    let expected = ["AfterAttributeName", "AfterAttributeQuoted", "AfterDoctypeName", "AfterInstructionTarget", "AfterPublicId",
        "AfterPublicKeyword", "AfterSystemId", "AfterSystemKeyword", "AmbiguousAmpersand", "AttributeName", "AttributeQuoted(34)",
        "AttributeQuoted(39)", "AttributeUnquoted", "BeforeAttributeName", "BeforeAttributeValue", "BeforeDoctypeName", "BeforePublicId",
        "BeforeSystemId", "BetweenIds", "BogusComment", "BogusDoctype", "Cdata", "CdataBracket", "CdataEnd", "Comment", "CommentEnd",
        "CommentEndBang", "CommentEndDash", "CommentLess", "CommentLessBang", "CommentLessBangDash", "CommentLessBangDashDash",
        "CommentStart", "CommentStartDash", "Data", "Decimal", "Doctype", "DoctypeName", "EndTagOpen", "Hex", "HexStart",
        "InstructionData", "InstructionOpen", "InstructionQuestion", "InstructionTarget", "MarkupDeclaration", "NamedReference",
        "NumericReference", "Plaintext", "PublicId(34)", "PublicId(39)", "Rawtext", "RawtextLess", "Rcdata", "RcdataLess", "Reference",
        "Script", "ScriptDouble", "ScriptDoubleDash", "ScriptDoubleDashDash", "ScriptDoubleEnd", "ScriptDoubleLess", "ScriptDoubleStart",
        "ScriptEscapeStart", "ScriptEscapeStartDash", "ScriptEscaped", "ScriptEscapedDash", "ScriptEscapedDashDash", "ScriptEscapedLess",
        "ScriptLess", "SelfClosing", "SystemId(34)", "SystemId(39)", "TagName", "TagOpen", "TextEndName", "TextEndOpen"];
    let missing: Vec<_> = expected.iter().filter(|state| !paused.contains(**state)).collect();
    // A state that only looks ahead reports the state it will continue in.
    assert!(missing.is_empty(), "never paused in {missing:?}");
    assert!(paused.iter().all(|state| expected.contains(&state.as_str())), "{paused:?}");
}

#[test]
fn pauses_deliver_finished_text_but_never_part_of_a_token() {
    let mut tokenizer = Tokenizer::new();
    assert!(matches!(tokenizer.next("ab&am", false, false, None).unwrap(), Token::Characters(text) if text == "ab"));
    // The possible name is presented again instead of being delivered early.
    assert!(matches!(tokenizer.next("ab&am", false, false, None).unwrap(), Token::Suspended(3)));
    assert!(matches!(tokenizer.next("am", false, false, None).unwrap(), Token::Suspended(0)));
    assert!(matches!(tokenizer.next("amp;c<b id=", false, false, None).unwrap(), Token::Characters(text) if text == "&c"));
    assert!(matches!(tokenizer.next("amp;c<b id=", false, false, None).unwrap(), Token::Suspended(11)));
    assert!(matches!(tokenizer.next("x", false, false, None).unwrap(), Token::Suspended(1)));
    let Token::Tag(tag) = tokenizer.next("y>", true, false, None).unwrap() else { panic!("expected the tag") };
    assert_eq!((tag.name.as_str(), tag.id.as_deref()), ("b", Some("xy")));
    assert!(matches!(tokenizer.next("y>", true, false, None).unwrap(), Token::End));
}

#[test]
fn a_cancelled_read_continues_without_losing_or_repeating_characters() {
    let long = "é\0x".repeat(9000);
    for (state, source) in [(State::Data, format!("{long}&amp;{long}")), (State::Data, format!("<{long} a{long}='{long}'>")),
        (State::Data, format!("<!--{long}-->z")), (State::Data, format!("<!doctype {long} system '{long}'>")),
        (State::Data, format!("<?a {long}>")), (State::Data, format!("&#{};", "0".repeat(20_000))),
        (State::Rcdata, format!("{long}</title >z")), (State::Script, format!("<!--{long}<script>{long}"))] {
        let expected = read(&source, state, "title", false, &[], true).unwrap();
        let mut tokenizer = Tokenizer::new();
        tokenizer.set_state(state);
        tokenizer.set_last_start_tag("title");
        tokenizer.record_errors();
        let polls = std::cell::Cell::new(0usize);
        // Every second check asks to stop.
        let check = || { polls.set(polls.get() + 1); if polls.get() % 2 == 0 { Err("stop".to_owned()) } else { Ok(()) } };
        let (mut seen, mut stopped) = (Vec::new(), 0);
        loop {
            match tokenizer.next(&source, true, false, Some(&check)) {
                Err(error) => { assert_eq!(error, "stop"); stopped += 1; }
                Ok(Token::End) => break,
                Ok(Token::Characters(text)) => match seen.last_mut() {
                    Some(Seen::Characters(before)) => before.push_str(&text),
                    _ => seen.push(Seen::Characters(text.into_owned())),
                },
                Ok(Token::Comment(text)) => seen.push(Seen::Comment(text.into_owned())),
                Ok(Token::Instruction { target, data }) => seen.push(Seen::Instruction(target, data)),
                Ok(Token::Doctype(token)) => seen.push(Seen::Doctype { name: token.name, public: token.public, system: token.system, force_quirks: token.force_quirks }),
                Ok(Token::Tag(tag)) => seen.push(Seen::Tag { name: tag.name, closing: tag.closing, self_closing: tag.self_closing, attrs: tag.attrs }),
                Ok(Token::Suspended(_)) => panic!("the stream was complete"),
            }
        }
        assert!(stopped >= 2, "{} bytes stopped {stopped} times", source.len());
        assert!(seen == expected.0 && tokenizer.errors() == expected.1, "a cancelled read changed its tokens");
    }
}

#[test]
fn many_attributes_keep_first_values_and_duplicate_evidence() {
    let names: Vec<_> = (0..200).map(|index| format!("a{index}")).collect();
    let source = format!("<x {} A7=late a150=late a199=late last=1>", names.iter().map(|name| format!("{name}={name}")).collect::<Vec<_>>().join(" "));
    let mut tokenizer = Tokenizer::new();
    tokenizer.record_errors();
    let Token::Tag(tag) = tokenizer.next(&source, true, false, None).unwrap() else { panic!("expected a tag") };
    assert_eq!(tag.attrs.len(), 201);
    assert!(names.iter().zip(&tag.attrs).all(|(name, (key, value))| key == name && value == name));
    assert_eq!(tag.attrs[200], ("last".into(), "1".into()));
    assert!(tag.duplicate_attributes);
    assert_eq!(tokenizer.errors().iter().filter(|error| error.code == "duplicate-attribute").count(), 3);
}

#[test]
fn token_text_holds_no_extra_storage() {
    let mut tokenizer = Tokenizer::new();
    let source = "<name first='one&amp;two' second=3><!--a\0b-->x&amp;y\0z</name>";
    loop {
        match tokenizer.next(source, true, false, None).unwrap() {
            Token::End => break,
            Token::Tag(tag) => for text in std::iter::once(&tag.name).chain(tag.attrs.iter().flat_map(|(name, value)| [name, value])) {
                assert_eq!(text.capacity(), text.len(), "{text:?}");
            },
            Token::Characters(std::borrow::Cow::Owned(text)) | Token::Comment(std::borrow::Cow::Owned(text)) => assert_eq!(text.capacity(), text.len(), "{text:?}"),
            _ => {}
        }
    }
}

#[test]
fn data_resumes_after_references_and_keeps_null_and_unfinished_markup_errors_in_order() {
    witness(State::Data, "A&#66;\0&lt;<", "\"AB\\0<<\"",
        "unexpected-null-character@6 eof-before-tag-name@12");
}

#[test]
fn instruction_data_keeps_literal_references_and_null_through_chunk_boundaries() {
    witness(State::Data, "<?x &amp;\0>tail", "instruction \"x\" \"&amp;\\0\" | \"tail\"", "");
}

#[test]
fn instruction_question_reconsumes_data_and_only_drops_the_closing_question_mark() {
    witness(State::Data, "<?x a??b???>z", "instruction \"x\" \"a??b??\" | \"z\"", "");
}

#[test]
fn suspending_at_each_delimiter_preserves_a_mixed_foreign_token_stream() {
    let input = "<!doctype html><!--ok--><g a='&amp;'><!--x--><![CDATA[<t>]]><?go now?></g>";
    let pauses: Vec<_> = (1..input.len()).collect();
    let whole = read(input, State::Data, "", true, &[], true).unwrap();
    assert_eq!(show(&whole.0), r#"doctype "html" missing missing | comment "ok" | <g a="&"> | comment "x" | "<t>" | instruction "go" "now" | </g>"#);
    assert!(whole.1.is_empty());
    assert_eq!(read(input, State::Data, "", true, &pauses, true).unwrap(), whole);
}

#[test]
fn refused_token_text_growth_preserves_the_prefix_and_allows_a_fresh_token() {
    let mut text = String::from("kept");
    let capacity = text.capacity();
    assert_eq!(reserve(&mut text, usize::MAX).unwrap_err(), "Cannot reserve HTML token text.");
    assert_eq!(text, "kept");
    assert_eq!(text.capacity(), capacity);
    reserve(&mut text, 2).unwrap();
    text.push_str("ok");
    assert_eq!(text, "keptok");
    witness(State::Data, "<p title='next'>", r#"<p title="next">"#, "");
}

#[test]
fn long_numeric_reference_cancellation_stops_the_document_and_fresh_attributes_are_clean() {
    let source = format!("<p id=first>before</p><b title='&#{}65;'>after</b>", "0".repeat(128 * 1024));
    let polls = std::cell::Cell::new(0);
    let cancel = || {
        polls.set(polls.get() + 1);
        if polls.get() == 12 { Err("stop reference".to_owned()) } else { Ok(()) }
    };
    assert_eq!(crate::html::parse_loaded_document(&source, &cancel).unwrap_err(), "stop reference");
    let fresh = crate::html::parse_loaded_document("<i title='&#66;'>clean</i>", &|| Ok(())).unwrap();
    assert_eq!((0..fresh.nodes.len()).filter_map(|i| fresh.attr(i, "title")).collect::<Vec<_>>(), ["B"]);
    let complete = crate::html::parse_loaded_document(&source, &|| Ok(())).unwrap();
    assert_eq!((0..complete.nodes.len()).filter_map(|i| complete.attr(i, "title")).collect::<Vec<_>>(), ["A"]);
}
