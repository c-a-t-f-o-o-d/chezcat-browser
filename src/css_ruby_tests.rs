//! The roles and the default styles of annotated texts.
use super::*;

fn styles(css: &str, body: &str) -> (Document, Vec<Style>) {
    let doc = crate::html::parse(&format!("<!doctype html><style>{css}</style><body>{body}"));
    let styles = compute(&doc, &HashMap::new()).into_iter().map(|style| Style::clone(&style)).collect();
    (doc, styles)
}

fn of(css: &str, body: &str, tag: &str) -> Style {
    let (doc, styles) = styles(css, body);
    let node = doc.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { tag: own, .. } if own == tag)).unwrap();
    styles[node].clone()
}

#[test]
fn the_elements_have_their_roles_and_small_letters() {
    let body = "<ruby><rb>a</rb><rp>(</rp><rt>b</rt><rtc><rt class=x>c</rt></rtc></ruby>";
    for (tag, role) in [("ruby", Role::Container), ("rb", Role::Base), ("rt", Role::Text), ("rtc", Role::TextContainer)] {
        let style = of("", body, tag);
        assert_eq!((style.ruby_role(), style.direction_scope), (Some(role), DirectionScope::Isolate), "{tag}");
        assert_eq!(of("ruby,rb,rt,rtc{display:inline;unicode-bidi:normal}", body, tag).ruby_role(), None, "{tag}");
    }
    assert_eq!(of("", body, "rp").display, Display::None);
    let small = of("body{font-size:20px;line-height:3}", body, "rt");
    assert!(matches!(small.line_height, LineHeight::Factor(factor) if factor == 1.0));
    assert!(small.font_size == 10.0 && small.white_space == WhiteSpace::NoWrap && small.text_justify == TextJustify::Ruby);
    let (doc, all) = styles("body{font-size:20px}", body);
    let inner = doc.nodes.iter().rposition(|node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "rt")).unwrap();
    assert_eq!(all[inner].font_size, 10.0);
}

#[test]
fn blocks_in_an_annotated_text_stand_in_the_line() {
    for (value, wanted) in [("block", "inline-block"), ("flex", "inline-flex"), ("grid", "inline-grid"), ("table", "inline-table"), ("block ruby", "ruby"), ("inline", "inline")] {
        for parent in ["ruby", "rb", "rt", "rtc"] {
            let style = of(&format!("i{{display:{value}}}"), &format!("<ruby>a<{parent}><i>x</i></{parent}></ruby>"), "i");
            assert_eq!(computed_style::style_display(&style), wanted, "{value} {parent}");
        }
    }
    assert_eq!(of("rt{position:absolute}", "<ruby>a<rt>b</ruby>", "rt").display, Display::Block);
}

#[test]
fn annotations_between_bases_run_down() {
    let vertical = |css: &str| of(css, "<ruby>a<rt>b</ruby>", "rt").writing.mode;
    assert_eq!(vertical("ruby{ruby-position:inter-character}"), WritingMode::VerticalRl);
    assert_eq!(vertical("ruby{ruby-position:over}"), WritingMode::HorizontalTb);
    assert_eq!(vertical("ruby{ruby-position:inter-character;writing-mode:vertical-lr}"), WritingMode::VerticalLr);
}
