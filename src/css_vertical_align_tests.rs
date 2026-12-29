use super::*;
use super::vertical_align::{text, AlignmentBaseline as Line, BaselineShift as Shift, BaselineSource as From};

fn own(source: &str) -> (From, Line, Shift) {
    let doc = crate::html::parse(&format!("<style>div{{font-size:20px;vertical-align:last middle 3px}}#a{{{source}}}</style><div><p id=a>x</p></div>"));
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
    let style = compute(&doc, &HashMap::new()).swap_remove(node);
    (style.baseline_source, style.alignment_baseline, style.baseline_shift.clone())
}

#[test]
fn the_shorthand_has_three_parts_in_any_order() {
    let px = |value| Shift::Length(Length::Px(value));
    for (value, expected, written) in [("baseline", (From::Auto, Line::Baseline, Shift::NONE), "baseline"), ("0", (From::Auto, Line::Baseline, Shift::NONE), "baseline"),
        ("super first", (From::First, Line::Baseline, Shift::Super), "first super"), ("5px TEXT-TOP last", (From::Last, Line::TextTop, px(5.0)), "last text-top 5px"),
        ("-1.5em", (From::Auto, Line::Baseline, px(-30.0)), "-30px"), ("center", (From::Auto, Line::Baseline, Shift::Center), "center"),
        ("25%", (From::Auto, Line::Baseline, Shift::Length(Length::Percent(25.0))), "25%"), ("mathematical bottom", (From::Auto, Line::Mathematical, Shift::Bottom), "mathematical bottom")] {
        let found = own(&format!("vertical-align:{value}"));
        assert_eq!(found, expected, "{value}");
        assert_eq!(text("vertical-align", (found.0, found.1, &found.2, Line::Baseline)).as_deref(), Some(written), "{value}");
        assert!(supports::declaration("vertical-align", value), "{value}");
    }
    let sum = own("vertical-align:calc(10% + 1em)");
    assert_eq!(text("baseline-shift", (sum.0, sum.1, &sum.2, Line::Baseline)).as_deref(), Some("calc(10% + 20px)"));
    for value in ["auto", "hanging", "text-before-edge", "3", "1px 2px", "first last", "middle central", "top bottom", "baseline baseline", "", "1s", "none", "max-content", "first middle 1px top"] {
        assert_eq!(own(&format!("vertical-align:sub;vertical-align:{value}")).2, Shift::Sub, "{value}");
        assert!(!supports::declaration("vertical-align", value), "{value}");
    }
}

#[test]
fn the_dominant_baseline_is_inherited() {
    let of = |parent: &str, own: &str| {
        let doc = crate::html::parse(&format!("<style>div{{{parent}}}#a{{{own}}}</style><div><p id=a>x</p></div>"));
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
        compute(&doc, &HashMap::new())[node].dominant_baseline
    };
    // `Baseline` stands for the first value, auto.
    for (value, line) in [("auto", Line::Baseline), ("text-bottom", Line::TextBottom), ("alphabetic", Line::Alphabetic), ("ideographic", Line::Ideographic), ("middle", Line::Middle), ("central", Line::Central),
        ("mathematical", Line::Mathematical), ("HANGING", Line::Hanging), ("text-top", Line::TextTop), ("text-before-edge", Line::TextTop), ("text-after-edge", Line::TextBottom)] {
        assert_eq!(of(&format!("dominant-baseline:{value}"), ""), line, "{value}");
        assert!(supports::declaration("dominant-baseline", value), "{value}");
    }
    assert_eq!(text("dominant-baseline", (From::Auto, Line::Baseline, &Shift::NONE, Line::Hanging)).as_deref(), Some("hanging"));
    assert_eq!(text("dominant-baseline", (From::Auto, Line::Middle, &Shift::NONE, Line::Baseline)).as_deref(), Some("auto"));
    for (own, line) in [("initial", Line::Baseline), ("unset", Line::Middle), ("inherit", Line::Middle), ("revert", Line::Middle), ("baseline", Line::Middle), ("top", Line::Middle), ("3px", Line::Middle)] {
        assert_eq!(of("dominant-baseline:middle", &format!("dominant-baseline:{own}")), line, "{own}");
    }
    // It is no part of the shorthand, and has no `baseline`.
    assert_eq!(of("dominant-baseline:middle", "vertical-align:top"), Line::Middle);
    for value in ["baseline", "sub", "", "middle top", "1px"] { assert!(!supports::declaration("dominant-baseline", value), "{value}"); }
}

#[test]
fn the_parts_are_set_alone_and_are_not_inherited() {
    assert_eq!(own(""), (From::Auto, Line::Baseline, Shift::NONE));
    assert_eq!(own("vertical-align:inherit"), (From::Last, Line::Middle, Shift::Length(Length::Px(3.0))));
    assert_eq!(own("vertical-align:first top;alignment-baseline:central"), (From::First, Line::Central, Shift::Top));
    assert_eq!(own("baseline-source:first;alignment-baseline:ideographic;baseline-shift:sub;vertical-align:4px"), (From::Auto, Line::Baseline, Shift::Length(Length::Px(4.0))));
    assert_eq!(own("vertical-align:first top;baseline-shift:unset;alignment-baseline:inherit"), (From::First, Line::Middle, Shift::NONE));
    assert_eq!(own("--a:text-top 2px;vertical-align:var(--a)"), (From::Auto, Line::TextTop, Shift::Length(Length::Px(2.0))));
    assert_eq!(own("--a:3;vertical-align:var(--a)"), (From::Auto, Line::Baseline, Shift::NONE));
    for (name, good, bad) in [("baseline-source", ["auto", "first", "last"], ["baseline", "1px", "first last"]), ("alignment-baseline", ["baseline", "middle", "text-bottom"], ["auto", "sub", "hanging"]), ("baseline-shift", ["super", "center", "-20%"], ["baseline", "middle", "auto"])] {
        for value in good { assert!(supports::declaration(name, value), "{name}:{value}"); }
        for value in bad { assert!(!supports::declaration(name, value), "{name}:{value}"); }
    }
}
