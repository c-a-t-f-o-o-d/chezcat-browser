//! Explicit single-layer background sizing through native CSS computation.
use super::*;

fn styles(source: &str) -> (Document, Vec<Style>) {
    let doc = crate::html::parse(&format!("<!doctype html><html><head><style>{source}</style></head><body><div id=parent><div id=target></div></div></body></html>"));
    let styles = compute_with_environment(&doc, &HashMap::new(), None,
        Some(MediaEnvironment { width: 800.0, height: 600.0, hover: Hover::Hover }));
    (doc, styles)
}
fn at<'a>(doc: &Document, values: &'a [Style], name: &str) -> &'a Style {
    &values[(0..doc.nodes.len()).find(|&n| doc.attr(n,"id") == Some(name)).unwrap()]
}

#[test]
fn explicit_background_size_literals_variables_and_atomic_invalid_values() {
    for (value, expected) in [
        ("100% 50%", BackgroundSize::Dimensions([Length::Percent(100.0), Length::Percent(50.0)])),
        ("32px", BackgroundSize::Dimensions([Length::Px(32.0), Length::Auto])),
        ("auto 24px", BackgroundSize::Dimensions([Length::Auto, Length::Px(24.0)])),
        ("0 0", BackgroundSize::Dimensions([Length::Px(0.0);2])),
        ("auto auto", BackgroundSize::Auto),
    ] {
        for declaration in [value.to_owned(),"var(--size)".to_owned()] {
            let (doc, computed) = styles(&format!("#target{{--size:{value};background-size:{declaration}}}"));
            assert_eq!(at(&doc,&computed,"target").background_size,expected,"{value}/{declaration}");
        }
    }
    for value in ["-1px 2px", "2px -1%", "cover auto", "1px 2px 3px", "1px,2px", "1 px", "3", "1.px", "1e999px", "NaNpx", "inherit auto", "auto / auto", "calc(1px / 0)", "calc(2px * 3px)"] {
        let (doc, computed) = styles(&format!("#target{{background-size:37px 19px;background-size:{value}}}"));
        assert_eq!(at(&doc,&computed,"target").background_size,BackgroundSize::Dimensions([Length::Px(37.0),Length::Px(19.0)]),"{value}");
    }
}

#[test]
fn explicit_background_size_computes_relative_units_before_inheritance() {
    let (doc, computed)=styles("html{font-size:10px}#parent{font-size:20px;background-size:2em 3rem}#target{font-size:5px;background-size:inherit}");
    for name in ["parent","target"] {
        assert_eq!(at(&doc,&computed,name).background_size,BackgroundSize::Dimensions([Length::Px(40.0),Length::Px(30.0)]));
    }
    let (doc, computed)=styles("#target{background-size:10vw calc(50% - 2vh)}");
    let BackgroundSize::Dimensions([width,height])=at(&doc,&computed,"target").background_size else {panic!("dimensions")};
    assert_eq!(width.resolve(200.0,0.0,0.0),Some(80.0));
    assert_eq!(height.resolve(200.0,0.0,0.0),Some(88.0));
    let (doc, computed)=styles("#target{background-size:calc(-2px) calc(10% - 20px)}");
    let BackgroundSize::Dimensions([width,height])=at(&doc,&computed,"target").background_size else {panic!("dimensions")};
    assert_eq!(width.resolve(100.0,0.0,0.0),Some(0.0));
    assert_eq!(height.resolve(100.0,0.0,0.0),Some(0.0));
}

#[test]
fn explicit_background_size_wide_reset_and_invalid_variable_follow_cascade() {
    for value in ["initial","unset","var(--missing)"] {
        let (doc, computed)=styles(&format!("#parent{{background-size:20px 30px}}#target{{background-size:40px 50px;background-size:{value}}}"));
        assert_eq!(at(&doc,&computed,"target").background_size,BackgroundSize::Auto,"{value}");
    }
}
