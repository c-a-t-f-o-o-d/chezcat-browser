use super::*;
use grid_tracks::{Breadth, Track};

fn columns(source: &str) -> Result<Option<String>, String> {
    let (mut work, mut copies) = (8 * 1024 * 1024, 8 * 1024 * 1024);
    grid_tracks::specified(source, &mut CssBudget::new(&mut work, &mut copies))
}

fn values(rules: &str, markup: &str) -> (Document, Vec<Style>) {
    let doc = crate::html::parse(&format!("<html><head><style>{rules}</style></head><body>{markup}</body></html>"));
    let styles = compute(&doc, &HashMap::new());
    (doc, styles)
}

fn by_id<'a>(doc: &Document, styles: &'a [Style], id: &str) -> &'a Style {
    &styles[(0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap()]
}

#[test]
fn grid_track_syntax_accepts_complete_lists_and_rejects_partial_or_negative_values() {
    for source in ["none", "100px 1fr", "25% minmax(0, 2fr)", "repeat(3, 1fr 20px)",
        "minmax(auto, 1fr) max-content min-content", "repeat(+2, minmax(0, 1fr))", "calc(20px + 10%) 1fr"] {
        assert!(columns(source).unwrap().is_some(), "{source}");
    }
    for source in ["", "repeat(0, 1fr)", "repeat(-1, 1fr)", "repeat(2.5, 1fr)", "repeat(2,)",
        "repeat(2, repeat(2, 1fr))", "-1px 1fr", "-1fr", "minmax(1fr, 2fr)", "minmax(0,)",
        "none 1fr", "1fr garbage", "1 fr", "minmax(0, 1fr", "1/**/fr"] {
        assert!(columns(source).unwrap().is_none(), "{source}");
    }
}

#[test]
fn grid_track_repeat_and_minmax_retain_independent_sizing_functions() {
    let (doc, styles) = values("#g{grid-template-columns:20px repeat(2,minmax(10px,1fr) 25%)}", "<div id=g></div>");
    let tracks = by_id(&doc, &styles, "g").grid_columns.tracks().unwrap();
    assert_eq!(tracks.len(), 5);
    assert_eq!(tracks[0], Track { min: Breadth::Length(Length::Px(20.0)), max: Breadth::Length(Length::Px(20.0)) });
    assert_eq!(tracks[1], Track { min: Breadth::Length(Length::Px(10.0)), max: Breadth::Flex(1.0) });
    assert_eq!(tracks[2], Track { min: Breadth::Length(Length::Percent(25.0)), max: Breadth::Length(Length::Percent(25.0)) });
    assert_eq!(tracks[1..3], tracks[3..5]);
}

#[test]
fn grid_track_cascade_distinguishes_invalid_literals_and_invalid_substituted_winners() {
    let (doc, styles) = values("#g,#bad{grid-template-columns:30px 1fr}#g{grid-template-columns:bad}#bad{grid-template-columns:var(--missing)}", "<div id=g></div><div id=bad></div>");
    assert!(by_id(&doc, &styles, "g").grid_columns.tracks().is_some());
    assert!(by_id(&doc, &styles, "bad").grid_columns.tracks().is_none());
}

#[test]
fn grid_track_variables_defaulting_and_stylesheet_rollback_share_one_cascade() {
    let (doc, styles) = values("#parent{--Cols:repeat(2,1fr);grid-template-columns:20px 1fr}#g{grid-template-columns:var(--Cols)}",
        "<div id=parent><div id=g style='grid-template-columns:revert-layer'></div><div id=inherit style='grid-template-columns:inherit'></div><div id=initial style='grid-template-columns:initial'></div></div>");
    assert_eq!(by_id(&doc, &styles, "g").grid_columns.tracks().unwrap().len(), 2);
    assert_eq!(by_id(&doc, &styles, "inherit").grid_columns, by_id(&doc, &styles, "parent").grid_columns);
    assert!(by_id(&doc, &styles, "initial").grid_columns.tracks().is_none());
}

#[test]
fn grid_track_font_lengths_compute_before_inheritance() {
    let (doc, styles) = values("#parent{font-size:10px;grid-template-columns:2em 1fr}#child{font-size:30px;grid-template-columns:inherit}",
        "<div id=parent><div id=child></div></div>");
    for id in ["parent", "child"] {
        assert_eq!(by_id(&doc, &styles, id).grid_columns.tracks().unwrap()[0].min, Breadth::Length(Length::Px(20.0)));
    }
}

#[test]
fn grid_track_resource_refusal_occurs_before_repeat_allocation_and_recovers() {
    for (mut work, mut copies) in [(32, 65536), (65536, 32)] {
        assert!(grid_tracks::specified("repeat(1000, minmax(0, 1fr))", &mut CssBudget::new(&mut work, &mut copies)).is_err());
    }
    assert!(columns("repeat(999999999999999999999999, 1fr)").is_err());
    assert_eq!(columns("10px 1fr").unwrap().as_deref(), Some("10px 1fr"));
}
