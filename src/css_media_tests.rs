//! Original computed-style and admission controls; App pixels/network are separate.
use super::*;

fn environment(width: u32, height: u32, hover: Hover) -> MediaEnvironment {
    MediaEnvironment { width:f64::from(width), height:f64::from(height), hover }
}

fn node(doc: &Document, id: &str) -> usize {
    doc.nodes.iter().enumerate()
        .find_map(|(index, _)| (doc.attr(index, "id") == Some(id)).then_some(index))
        .unwrap()
}

fn query_applies(query: &str, environment: MediaEnvironment) -> bool {
    let mut doc = crate::html::parse(&format!(
        "<style>#target{{width:13px}}@media {query}{{#target{{width:91px}}}}</style><div id=target>Original</div>"
    ));
    doc.media_environment = Some(environment);
    let styles = compute(&doc, &HashMap::new());
    styles[node(&doc, "target")].width == Length::Px(91.0)
}

#[test]
fn css_media_types_alternatives_and_physical_pixel_boundaries() {
    let env = environment(640, 480, Hover::Hover);
    for (query, expected) in [
        ("screen", true), ("all", true), ("print", false),
        ("only screen and (width:640px)", true),
        ("not print", true), ("not screen", false),
        ("print, screen and (width:640px)", true),
        ("print, screen and (min-width:641px)", false),
        ("screen and (min-width:640px) and (max-width:640px) and (height:480px)", true),
        ("(min-width:641px)", false), ("(max-width:639px)", false),
        ("(min-height:480px) and (max-height:480px)", true),
        ("(height:481px)", false),
        ("ScReEn AnD (MIN-WIDTH:640PX)", true),
    ] {
        assert_eq!(query_applies(query, env), expected, "{query}");
    }
    let fractional = MediaEnvironment { width:1023.6, height:600.25, hover:Hover::Hover };
    assert!(!query_applies("(min-width:1024px)", fractional));
    assert!(query_applies("(max-width:1023.75px)", fractional));
    assert!(!query_applies("(min-height:600.5px)", fractional));
    assert!(query_applies("(min-width:1024px)", MediaEnvironment { width:1024.0, ..fractional }));
    assert!(!query_applies("(min-width:0px)", MediaEnvironment { width:f64::NAN, ..fractional }));
}

#[test]
fn css_media_viewport_ranges_keep_fractional_edges_and_match_media_readback() {
    let env = MediaEnvironment { width: 1023.75, height: 480.0, hover: Hover::Hover };
    for (query, expected, serialized) in [
        ("(width>=64rem)", false, "(width >= 64rem)"),
        ("( WIDTH < 1024PX )", true, "(width < 1024px)"),
        ("(1023.75px=width)", true, "(1023.75px = width)"),
        ("(30EM<height)", false, "(30em < height)"),
        ("(40rem<WIDTH<=1023.75px)", true, "(40rem < width <= 1023.75px)"),
        ("(64rem>width>=640px)", true, "(64rem > width >= 640px)"),
        ("screen and (height>480px)", false, "screen and (height > 480px)"),
    ] {
        assert_eq!(query_applies(query, env), expected, "{query}");
        let media = serialize_media_query_list(query);
        assert_eq!(media, serialized);
        assert_eq!(media_query_list_matches(&media, Some(env)), expected);
    }
    for body in [
        "width == 10px", "width > = 640px", "width >= 2", "min-width > 1px",
        "height > width", "10px <= 20px", "20em < width > 64em", "0 = width <= 50px",
        "70rem < width < invalid", "height < 10px < 20px", "0 < height < 600px < 700px",
    ] {
        let query = format!("not screen and ({body})");
        assert_eq!(serialize_media_query_list(&query), "not all", "{body}");
        assert!(!query_applies(&query, env), "{body}");
    }
}

#[test]
fn css_media_range_switches_navigation_from_blocks_to_a_flex_row() {
    let doc = crate::html::parse("<style>
        nav,button{display:block} button{width:96px;height:32px}
        @media (width>=64rem){nav{display:flex}}
        </style><nav><button>First</button><button>Next</button></nav>");
    let narrow = crate::layout::layout(&doc, 1023);
    let wide = crate::layout::layout(&doc, 1024);
    assert_eq!(narrow.controls[0].x, narrow.controls[1].x);
    assert!(narrow.controls[0].y < narrow.controls[1].y);
    assert_eq!(wide.controls[0].y, wide.controls[1].y);
    assert!(wide.controls[0].x < wide.controls[1].x);
}

#[test]
fn css_media_light_content_default_matches_only_supported_palette_conditions() {
    let env = environment(640, 480, Hover::Hover);
    for (query, expected) in [
        ("(prefers-color-scheme)", true),
        ("(PREFERS-COLOR-SCHEME: Light)", true),
        ("(prefers-color-scheme:dark)", false),
        ("not screen and (prefers-color-scheme:dark)", true),
        ("screen and (prefers-color-scheme:light) and (min-width:40rem)", true),
        ("(prefers-color-scheme:light) and (min-width:40.01rem)", false),
        ("not screen and (prefers-color-scheme:sepia)", false),
        ("not screen and (prefers-color-scheme:)", false),
    ] {
        assert_eq!(query_applies(query, env), expected, "{query}");
    }
    for (condition, expected) in [
        (" ( PREFERS-COLOR-SCHEME: LIGHT ) ", Some(true)),
        ("(prefers-color-scheme:dark)", Some(false)),
        ("(forced-colors:none)", Some(true)),
        ("(forced-colors:active)", Some(false)),
        ("(prefers-color-scheme: light) trailing", None),
        ("(prefers-color-scheme: dark) and (width: 0)", None),
        ("(prefers-color-scheme: invalid)", None),
        ("(width: -1px)", None),
    ] {
        assert_eq!(media::matches(condition, None), expected == Some(true), "{condition}");
    }
}

#[test]
fn css_media_real_document_environment_changes_width_height_and_hover() {
    let mut doc = crate::html::parse(
        "<style>#target{width:20px;height:17px;color:#111111;background:#222222}
        @media screen and (min-width:700px){#target{width:113px}}
        @media (min-height:600px){#target{height:47px}}
        @media (hover:hover){#target{color:#13579b}}
        @media (hover:none){#target{background:#2468ac}}
        </style><div id=target>Original</div>"
    );
    let target = node(&doc, "target");
    doc.media_environment = Some(environment(800, 640, Hover::Hover));
    let wide = compute(&doc, &HashMap::new());
    assert_eq!(wide[target].width, Length::Px(113.0));
    assert_eq!(wide[target].height, Length::Px(47.0));
    assert_eq!(wide[target].color, 0x13579b);
    assert_eq!(wide[target].background, Some(0x222222));
    doc.media_environment = Some(environment(500, 400, Hover::None));
    let narrow = compute(&doc, &HashMap::new());
    assert_eq!(narrow[target].width, Length::Px(20.0));
    assert_eq!(narrow[target].height, Length::Px(17.0));
    assert_eq!(narrow[target].color, 0x111111);
    assert_eq!(narrow[target].background, Some(0x2468ac));
    doc.media_environment = Some(environment(800, 640, Hover::Hover));
    assert_eq!(compute(&doc, &HashMap::new())[target].width, wide[target].width);
}

#[test]
fn css_media_unknown_features_stay_nonmatching_under_negation_unlike_media_types() {
    let env = environment(640, 480, Hover::Hover);
    assert!(!query_applies("screen and (original-unknown-feature: yes)", env));
    assert!(!query_applies("not screen and (original-unknown-feature: yes)", env));
    assert!(!query_applies("screen and (hover:unknown)", env));
    assert!(!query_applies("not screen and (hover:unknown)", env));
    assert!(!query_applies("print, (original-unknown-feature: yes)", env));
    assert!(query_applies("not original-unknown-media-type", env));
}

#[test]
fn css_media_malformed_conditions_do_not_apply_a_prefix_or_invert_to_true() {
    let env = environment(640, 480, Hover::Hover);
    for query in [
        "screen and (min-width:640px) garbage",
        "screen and (width:640px) and",
        "not screen and (width:)",
        "not screen and (width:640remx)",
        "not screen and (width:12px:extra)",
        "only", "not", "screen and ((width:640px) garbage)",
        "not screen and (width:éa)",
        "screen and (width:640\u{a0}px)",
    ] {
        assert!(!query_applies(query, env), "Malformed query granted a rule: {query}");
    }
}

#[test]
fn css_media_nested_rules_keep_source_order_and_external_background_owner() {
    let mut doc = crate::html::parse(
        "<link id=sheet rel=stylesheet href=theme.css><style>
        @media screen and (min-width:700px){#target{color:#abcdef}}
        </style><div id=target>Original</div>"
    );
    let sheet = node(&doc, "sheet");
    let target = node(&doc, "target");
    let external = HashMap::from([(sheet, String::from(
        "#target{width:19px;height:11px;color:#111111;background-image:url('Base/Keep.PNG')}
        @media screen and (min-width:700px){
          #target{width:131px;color:#222222;background-image:url('Media/Active.PNG')}
          @media (max-height:700px){#target{height:53px;width:145px;color:#333333}}
          #target{height:61px;color:#444444}
          @media print{#target{width:999px}}
        }
        #target{color:#555555}"
    ))]);
    doc.media_environment = Some(environment(800, 600, Hover::Hover));
    let active = compute(&doc, &external);
    assert_eq!(active[target].width, Length::Px(145.0), "nested later rule wins over its earlier outer rule");
    assert_eq!(active[target].height, Length::Px(61.0), "outer rule after nested block retains its order");
    assert_eq!(active[target].color, 0xabcdef, "later document sheet retains priority");
    let image = active[target].background_image.as_ref().unwrap();
    assert_eq!(image.url, "Media/Active.PNG");
    assert_eq!(image.stylesheet, Some(sheet));
    doc.media_environment = Some(environment(500, 600, Hover::Hover));
    let inactive = compute(&doc, &external);
    assert_eq!(inactive[target].width, Length::Px(19.0));
    assert_eq!(inactive[target].height, Length::Px(11.0));
    assert_eq!(inactive[target].color, 0x555555);
    assert_eq!(inactive[target].background_image.as_ref().unwrap().url, "Base/Keep.PNG");
    assert_eq!(inactive[target].background_image.as_ref().unwrap().stylesheet, Some(sheet));
}

#[test]
fn css_media_inactive_descendants_are_counted_and_refusal_has_no_applied_prefix() {
    let source = "#target{color:red}@media print{#target{color:green}@media screen{#target{width:99px}}}#target{height:31px}";
    let limits = StylesheetLimits { sheet_bytes:8192, document_bytes:16384, rules:6 };
    let usage = limits.accept(source, StylesheetUsage::default()).unwrap();
    assert_eq!(usage.rules, 6, "containers and inactive descendants all consume the allowance");
    assert_eq!(usage.bytes, source.len());
    let smaller = StylesheetLimits { rules:5, ..limits };
    assert!(smaller.accept(source, StylesheetUsage::default()).is_err());
    let mut doc = crate::html::parse(&format!(
        "<style>{source}</style><style>#target{{color:blue;width:37px}}</style><div id=target>Original</div>"
    ));
    doc.stylesheet_limits = smaller;
    doc.media_environment = Some(environment(800, 600, Hover::Hover));
    let target = node(&doc, "target");
    let styles = compute(&doc, &HashMap::new());
    assert_eq!(styles[target].color, 0x0000ff);
    assert_eq!(styles[target].width, Length::Px(37.0));
    assert_eq!(styles[target].height, Length::Auto, "refused sheet's tail must not be applied");
    assert_eq!(stylesheet_usage(&doc, &HashMap::new()).rules, 1,
        "whole refused source must not consume a later valid sheet's budget");
    assert_eq!(stylesheet_diagnostics(&doc, &HashMap::new()).len(), 1);
    assert_eq!(limits.accept(source, StylesheetUsage::default()).unwrap(), usage,
        "a fresh sufficient policy remains usable after refusal");
}

#[test]
fn css_media_conditional_font_faces_follow_their_condition() {
    let source = "@font-face{font-family:Top;src:url('Fonts/Keep.TTF')}
        @media screen{@font-face{font-family:Conditional;src:url('Fonts/Never.TTF')}#target{width:83px}}
        @media print{@font-face{font-family:Print;src:url('Fonts/Print.TTF')}}";
    let faces = font_faces(source);
    let families: Vec<&str> = faces.iter().map(|face| face.family.as_str()).collect();
    assert_eq!(families, ["Top", "Conditional"], "a face for print is no face on a screen");
    assert_eq!(faces[0].family, "Top");
    match &faces[0].sources[0] {
        FontSource::Url { url, .. } => assert_eq!(url, "Fonts/Keep.TTF"),
        _ => panic!("original top-level URL was not retained"),
    }
    let mut doc = crate::html::parse(&format!(
        "<style>{source}</style><div id=target style='font-family:Conditional'>Original</div>"
    ));
    doc.media_environment = Some(environment(800, 600, Hover::Hover));
    let style = compute(&doc, &HashMap::new());
    assert_eq!(style[node(&doc, "target")].width, Length::Px(83.0),
        "a nested face must not swallow adjacent active ordinary rules");
    // This tests discovery only. The page font tests load the files.
}

#[test]
fn css_media_orientation_and_boolean_features_use_the_current_viewport() {
    let wide = environment(960, 540, Hover::Hover);
    assert_eq!(serialize_media_query_list("(Orientation: PORTRAIT)"), "(orientation: portrait)");
    assert_eq!(serialize_media_query_list("(min-width)"), "not all");
    let square = environment(540, 540, Hover::None);
    let tall = environment(540, 960, Hover::Unknown);
    for (query, expected) in [
        ("screen and (orientation: landscape) and (hover)", [true, false, false]),
        ("(Orientation: PORTRAIT)", [false, true, true]),
        ("(width) and (height) and (orientation)", [true, true, true]),
        ("not screen and (hover)", [false, true, false]),
        ("not screen and (orientation: sideways)", [false, false, false]),
        ("(min-width)", [false, false, false]),
    ] {
        let media = serialize_media_query_list(query);
        for (env, matches) in [wide, square, tall].into_iter().zip(expected) {
            assert_eq!(query_applies(query, env), matches, "{query}");
            assert_eq!(media_query_list_matches(&media, Some(env)), matches, "{media}");
        }
    }
    assert!(!query_applies("(width)", environment(0, 480, Hover::Hover)));
    assert!(!query_applies("(height)", environment(640, 0, Hover::Hover)));
    assert!(!media_query_list_matches("(orientation: portrait)", None));
}

#[test]
fn cascade_layers_order_across_sheets_before_specificity_and_reverse_important() {
    let doc = crate::html::parse("<style>@layer base, theme</style>\
        <link id=sheet rel=stylesheet href=theme.css>\
        <style>@layer base{div{color:red!important}#item{--pad:3px;height:10px!important;\
            width:90px;min-width:40px}}\
        div{width:120px;color:green!important;min-width:10px!important}\
        </style><div id=item style='height:20px!important'></div>");
    let external = HashMap::from([(node(&doc, "sheet"), String::from(
        "@layer theme{#item{color:blue!important}div{--pad:11px;padding-inline:var(--pad);\
            width:100px;height:15px!important;min-width:60px}}"
    ))]);
    let styles = compute(&doc, &external);
    let item = &styles[node(&doc, "item")];
    assert_eq!(item.padding[3], Length::Px(11.0));
    assert_eq!(item.color, 0xff0000);
    assert_eq!(item.width, Length::Px(120.0));
    assert_eq!(item.height, Length::Px(20.0));
    assert_eq!(item.min_width, Length::Px(10.0));
}

#[test]
fn cascade_layers_nested_reopened_and_anonymous_keep_their_own_order() {
    let doc = crate::html::parse("<style>\
        @layer shell.layout{#item{width:180px;height:10px!important}}\
        @layer shell{div{width:200px;height:20px!important}\
            @layer layout{#item{height:15px!important}}}\
        @layer {#item{margin:2px;padding:4px!important}}\
        @layer {div{margin:8px;padding:6px!important}}\
        @layer outer, invalid {div{width:300px}}\
        @layer 123 {div{width:400px}}\
        </style><div id=item></div>");
    let styles = compute(&doc, &HashMap::new());
    let item = &styles[node(&doc, "item")];
    assert_eq!(item.width, Length::Px(200.0));
    assert_eq!(item.height, Length::Px(15.0));
    assert_eq!(item.margin, [const { Length::Px(8.0) }; 4]);
    assert_eq!(item.padding, [const { Length::Px(4.0) }; 4]);
}

#[test]
fn cascade_layers_register_only_active_names_and_charge_inactive_descendants() {
    let source = "@media print{@layer last{div{height:12px}}}\
        @layer first{#item{color:red}}@layer last{div{color:blue}}";
    let doc = crate::html::parse(&format!("<style>{source}</style><div id=item></div>"));
    let styles = compute(&doc, &HashMap::new());
    let item = &styles[node(&doc, "item")];
    assert_eq!(item.color, 0x0000ff);
    assert_eq!(item.height, Length::Auto);
    let limits = StylesheetLimits { rules: 6, ..StylesheetLimits::default() };
    assert!(limits.accept(source, StylesheetUsage::default()).is_err());
    assert!(limits.accept("@layer a.b.c, d.e, f.g;", StylesheetUsage::default()).is_err());
    assert!(limits.accept("@layer a.b.c, d.e, f;", StylesheetUsage::default()).is_ok());
}
