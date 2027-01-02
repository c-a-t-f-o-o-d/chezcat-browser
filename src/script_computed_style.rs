//! Live, read-only computed custom properties, overflow axes, position and transform.
//! CSSOM getComputedStyle is NewObject: handles retain only the genuine element
//! and owner, never inline text, a stale cascade, or a second style resolver.
use super::*;

#[cfg(test)]
#[path = "script_computed_grid_alignment_tests.rs"]
mod grid_alignment_tests;

#[cfg(test)]
#[path = "script_computed_alias_tests.rs"]
mod alias_tests;

#[cfg(test)]
#[path = "script_computed_unknown_tests.rs"]
mod unknown_tests;

#[cfg(test)]
#[path = "script_declaration_parent_tests.rs"]
mod declaration_parent_tests;

#[cfg(test)]
#[path = "script_computed_text_tests.rs"]
mod computed_text_tests;

#[path = "script_computed_transform.rs"]
mod transform;

#[cfg(test)]
#[path = "script_computed_whitespace_tests.rs"]
mod whitespace_tests;

#[cfg(test)]
mod order_tests {
    use super::*;

    fn fixture() -> (Document, Forms, Page) {
        let mut doc = crate::html::parse(
            "<!doctype html><html><head><style>#parent{display:flex;order:9;--Rank:3}\
             #tile{order:var(--Rank)}</style></head><body><div id=parent>\
             <div id=tile></div><div id=other></div></div></body></html>"
        );
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
        page.set_geometry(crate::script_geometry::Geometry::new(
            640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty(),
        ));
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        (doc, forms, page)
    }

    fn run(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
        let result = page.console_eval(doc, forms, source);
        assert_eq!(result.errors, 0, "{source}\n{}", page.report());
    }

    #[test]
    fn order_cssom_normalization_conversion_invalid_values_and_live_readback() {
        let (mut doc, mut forms, mut page) = fixture();
        run(&mut doc, &mut forms, &mut page, r#"
var tile=document.getElementById('tile'),style=tile.style,computed=getComputedStyle(tile),calls=0;
var observer=new MutationObserver(function(){});observer.observe(tile,{attributes:true,attributeOldValue:true});
if(computed.order!=='3'||!('order' in style)||style.order!=='')throw 'initial order';
style.order={toString:function(){calls++;return '-0007';}};
if(calls!==1||style.order!=='-7'||computed.getPropertyValue('order')!=='-7'||observer.takeRecords().length!==1)
    throw 'exact conversion';
var original=tile.getAttribute('style');
style.order='auto';style.order='3.5';style.order='1e2';style.setProperty('order','4px');
if(tile.getAttribute('style')!==original||observer.takeRecords().length)throw 'invalid mutation';
var failed=false;try{style.order=Symbol('invalid');}catch(error){failed=error instanceof TypeError;}
if(!failed||tile.getAttribute('style')!==original||observer.takeRecords().length)throw 'symbol mutation';
style.order=null;
if(style.order!==''||computed.order!=='3'||observer.takeRecords().length!==1)throw 'null removal';
style.cssText='order:+00000000005;order:auto';
if(style.order!=='5'||computed.order!=='5'||style.cssText!=='order: 5;')throw 'whole declaration';
style.order='var(--Rank)';
if(style.order!=='var(--Rank)'||computed.order!=='3')throw 'custom property case';
"#);
        let huge = format!("-9{}", "0".repeat(80));
        run(&mut doc, &mut forms, &mut page, &format!(
            "style.order='{huge}';if(style.order!=='{huge}'||computed.order!=='{huge}')throw 'large integer';"
        ));
    }

    #[test]
    fn order_cssom_defaulting_variable_changes_priority_and_readonly_snapshot() {
        let (mut doc, mut forms, mut page) = fixture();
        run(&mut doc, &mut forms, &mut page, r#"
var parent=document.getElementById('parent'),tile=document.getElementById('tile'),style=tile.style,computed=getComputedStyle(tile);
if(getComputedStyle(document.getElementById('other')).order!=='0')throw 'order inherited';
style.order='inherit';if(computed.order!=='9')throw 'explicit inheritance';
style.order='revert-layer';if(computed.order!=='3')throw 'stylesheet rollback';
parent.style.setProperty('--Rank','-4');if(computed.order!=='-4')throw 'live variable';
style.order='var(--missing)';if(computed.order!=='0')throw 'invalid substituted winner';
style.order='initial';if(computed.order!=='0')throw 'initial';
style.setProperty('order','2','important');
if(style.order!=='2'||computed.order!=='2')throw 'important write';
style.setProperty('order','8','not-priority');if(computed.order!=='2')throw 'bad priority changed state';
if(style.removeProperty('order')!=='2'||computed.order!=='-4')throw 'removal';
"#);
        let failed = page.console_eval(&mut doc, &mut forms, "computed.order='6';");
        assert_eq!(failed.errors, 1);
        run(&mut doc, &mut forms, &mut page, "if(computed.order!=='-4')throw 'readonly declaration changed';");
    }

    #[test]
    fn order_cssom_storage_refusal_preserves_attribute_and_observation_then_recovers() {
        let (mut doc, mut forms, mut page) = fixture();
        run(&mut doc, &mut forms, &mut page,
            "var tile=document.getElementById('tile'),before=tile.getAttribute('style');\
             var observer=new MutationObserver(function(){});observer.observe(tile,{attributes:true,attributeOldValue:true});"
        );
        let limit = page.state.retained_limit;
        page.state.retained_limit = page.state.retained;
        let generation = page.state.dom_commits;
        let failed = page.console_eval(&mut doc, &mut forms, "tile.style.order='-7';");
        assert_eq!(failed.errors, 1);
        assert_eq!(page.state.dom_commits, generation);
        page.state.retained_limit = limit;
        run(&mut doc, &mut forms, &mut page,
            "if(tile.getAttribute('style')!==before||observer.takeRecords().length)throw 'refusal leaked';\
             tile.style.order='-7';if(tile.style.order!=='-7'||getComputedStyle(tile).order!=='-7'||observer.takeRecords().length!==1)throw 'recovery';"
        );
    }

    #[test]
    fn order_cssom_comments_use_shared_token_boundaries_for_all_mutation_paths() {
        let (mut doc, mut forms, mut page) = fixture();
        run(&mut doc, &mut forms, &mut page, r#"
var tile=document.getElementById('tile'),style=tile.style,computed=getComputedStyle(tile);
style.order='/*var(--ignored)*/+002';
if(style.order!=='2'||computed.order!=='2')throw 'commented direct integer';
style.setProperty('order','/*;{}!@*/-003');
if(style.order!=='-3'||computed.order!=='-3')throw 'commented setProperty integer';
var before=tile.getAttribute('style');
style.order='1/**/2';style.setProperty('order','+/**/2');style.order='in/**/herit';
if(tile.getAttribute('style')!==before||computed.order!=='-3')throw 'comment joined separate tokens';
style.cssText='order:/*leading*/+0006/*trailing*/';
if(style.order!=='6'||computed.order!=='6'||style.cssText!=='order: 6;')throw 'commented whole block';
style.order='/*lead*/var(--Rank, -1)/*tail*/';
if(computed.order!=='3')throw 'commented variable';
"#);
    }

    #[test]
    fn order_cssom_parser_allowances_refuse_before_mutation_and_recover() {
        let (mut doc, mut forms, mut page) = fixture();
        let target = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("tile")).unwrap();
        let source = "/*var(--ignored)*/var(--Rank,-7)";
        let before = doc.attr(target, "style").map(str::to_owned);
        let generation = page.state.dom_commits;
        for (work, copies) in [(source.len() * 3, usize::MAX), (usize::MAX, source.len() * 3)] {
            page.begin_job();
            page.state.host_work = work;
            page.state.copy_work = copies;
            let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
            assert!(bridge.set_style(target, "order", source, "").is_err());
            assert_eq!(bridge.doc.attr(target, "style"), before.as_deref());
            assert_eq!(bridge.state.dom_commits, generation);
        }
        page.begin_job();
        {
            let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
            bridge.set_style(target, "order", source, "").unwrap();
        }
        let stored = doc.attr(target, "style").unwrap().to_owned();
        for (work, copies) in [(stored.len() * 3, usize::MAX), (usize::MAX, stored.len() * 3)] {
            page.begin_job();
            page.state.host_work = work;
            page.state.copy_work = copies;
            let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
            assert!(bridge.get_style(target, "order").is_err());
            assert_eq!(bridge.doc.attr(target, "style"), Some(stored.as_str()));
        }
        run(&mut doc, &mut forms, &mut page,
            "if(getComputedStyle(document.getElementById('tile')).order!=='3')throw 'parser allowance recovery';");
    }
}

const BASE: u32 = 0x8400_0000;
const END: u32 = 0x8500_0000;
pub(super) fn index(handle: u32) -> Option<usize> {
    (BASE..END)
        .contains(&handle)
        .then(|| (handle - BASE) as usize)
}

#[cfg(test)]
mod canvas_tests {
    use super::*;

    #[test]
    fn canvas_current_color_samples_the_live_cascade_only_when_setting_fill_style() {
        let mut doc = crate::html::parse(
            "<html><head><style>.harbor{color:#164063}.brass{color:#aa7722}</style></head>\
             <body><div class=harbor id=parent><canvas id=sheet></canvas></div></body></html>",
        );
        doc.scripting_enabled = true;
        let canvas = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("sheet")).unwrap();
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        page.set_geometry(crate::script_geometry::Geometry::new(
            640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty(),
        ));
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        for source in [
            "var sheet=document.getElementById('sheet'), container=document.getElementById('parent'), ctx=sheet.getContext('2d');\
             ctx.fillStyle='currentColor';if(ctx.fillStyle!=='#164063')throw 'initial inherited class';",
            "container.className='brass';if(ctx.fillStyle!=='#164063')throw 'stored color changed prematurely';\
             ctx.fillStyle='currentColor';if(ctx.fillStyle!=='#aa7722')throw 'live inherited class';",
            "sheet.setAttribute('style','color:#764291');if(ctx.fillStyle!=='#aa7722')throw 'stored class changed';\
             ctx.fillStyle='currentColor';if(ctx.fillStyle!=='#764291')throw 'own foreground';",
            "container.removeChild(sheet);ctx.fillStyle='currentColor';if(ctx.fillStyle!=='#000000')throw 'detached color';\
             container.appendChild(sheet);ctx.fillStyle='currentColor';if(ctx.fillStyle!=='#764291')throw 'reattached color';",
        ] {
            let result = page.console_eval(&mut doc, &mut forms, source);
            assert_eq!(result.errors, 0, "{source}\n{}", page.report());
        }

        page.begin_job();
        let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
        bridge.state.copy_work = 0;
        assert_eq!(bridge.canvas_current_color(canvas).unwrap(), Some(0xff76_4291), "cached scalar read");
        bridge.state.geometry.as_mut().unwrap().invalidate();
        assert!(bridge.canvas_current_color(canvas).unwrap_err().contains("limit"));
        assert_eq!(bridge.state.copy_work, 0);
        bridge.state.host_work = 0;
        assert!(bridge.canvas_current_color(canvas).unwrap_err().contains("limit"));
    }
}

#[cfg(test)]
mod overflow_tests {
    use super::*;

    fn fixture() -> (Document, Forms, Page, usize) {
        let mut doc=crate::html::parse("<!doctype html><head><link id=sheet rel=stylesheet href=theme.css></head><body><div id=target class=mixed>Original</div>");
        doc.scripting_enabled = true;
        let find = |name: &str| {
            (0..doc.nodes.len())
                .find(|&node| doc.attr(node, "id") == Some(name))
                .unwrap()
        };
        let (sheet, target) = (find("sheet"), find("target"));
        let mut sheets = HashMap::new();
        sheets.insert(
            sheet,
            ".mixed{overflow:hidden visible;--control:actual}.open{overflow:visible clip}".into(),
        );
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        let location = crate::navigation::address(
            "https://overflow-members.test/page",
            &crate::navigation::Location::home(),
        )
        .unwrap();
        page.set_location(&location);
        page.set_resource_base(&location);
        page.set_geometry(crate::script_geometry::Geometry::new(
            640,
            480,
            1.0,
            &sheets,
            HashMap::new(),
            &crate::fonts::Book::empty(),
        ));
        assert_eq!(
            page.start(&mut doc, &mut forms, &[]).errors,
            0,
            "{}",
            page.report()
        );
        (doc, forms, page, target)
    }

    #[test]
    fn computed_overflow_protocol_membership_and_attribute_case_track_live_declaration() {
        let (mut doc, mut forms, mut page, _) = fixture();
        let out=page.console_eval(&mut doc,&mut forms,r#"
var target=document.getElementById('target'),saved=getComputedStyle(target);
if(saved.getPropertyValue('--control').trim()!=='actual')throw 'real sheet positive';
for(var property of ['overflow','overflowX','overflowY','getPropertyValue']){if(!(property in saved))throw 'admitted member absent';}
for(var property of ['Overflow','OverflowX','overflowx','OVERFLOW']){if(property in saved)throw 'ordinary attribute case was folded';}
if(saved.overflow!=='hidden auto'||saved.overflowX!=='hidden'||saved.overflowY!=='auto'||saved.getPropertyValue('OVERFLOW-X')!=='hidden'||saved.getPropertyValue('OvErFlOw-Y')!=='auto')throw 'CSS-name case and camel-case attributes disagree';
target.className='open';if(saved.overflow!=='visible clip'||saved.overflowY!=='clip')throw 'membership/reads detached from live cascade';
document.body.removeChild(target);if(!('overflowX' in saved)||saved.overflow!==''||saved.overflowY!=='')throw 'detached declaration lost interface or leaked values';
document.body.appendChild(target);if(saved.overflow!=='visible clip')throw 'reconnection ignored current cascade';
"#);
        assert_eq!(out.errors, 0, "{}", page.report());
        assert!(!page.has_navigation_request());
    }

    #[test]
    fn computed_overflow_protocol_unequal_axes_charge_exact_serialization_before_copy() {
        let (mut doc, mut forms, mut page, target) = fixture();
        let commits = page.state.dom_commits;
        let mut bridge = Bridge {
            doc: &mut doc,
            forms: &mut forms,
            state: &mut page.state,
        };
        let Value::Host(handle) = bridge
            .create_computed_style(&[Value::Host(node_handle(target))])
            .unwrap()
        else {
            panic!("genuine computed declaration");
        };
        assert!(
            matches!(bridge.get(handle,"overflow").unwrap(),Value::String(value) if value=="hidden auto")
        );
        for (property, value) in [
            ("overflow", "hidden auto"),
            ("overflowX", "hidden"),
            ("overflowY", "auto"),
        ] {
            bridge.state.copy_work = value.len() - 1;
            assert!(
                bridge.get(handle, property).is_err(),
                "underfunded {property}"
            );
            assert_eq!(bridge.state.copy_work, 0);
            bridge.state.copy_work = value.len();
            assert!(
                matches!(bridge.get(handle,property).unwrap(),Value::String(text) if text==value)
            );
            assert_eq!(bridge.state.copy_work, 0);
        }
        bridge.state.copy_work = "hidden auto".len();
        assert!(
            matches!(bridge.computed_property_value(handle,&[Value::String("OVERFLOW".into())]).unwrap(),Value::String(value) if value=="hidden auto")
        );
        assert_eq!(bridge.state.copy_work, 0);
        assert_eq!(bridge.state.dom_commits, commits);
    }
}

pub(super) struct Declaration {
    node: usize,
    owner: u32,
}

#[derive(Clone, Copy)]
enum ComputedProperty {
    FontWeight,
    ImageRendering,
    ObjectFit,
    ObjectPosition,
    TextIndent,
    LineHeight,
    Display,
    Color,
    Visibility,
    ContentVisibility,
    PointerEvents,
    Float,
    Clear,
    ZIndex,
    Order,
    JustifyItems,
    JustifySelf,
    TabSize,
    WordSpacing,
    LetterSpacing,
    OverflowWrap,
    WordBreak,
    Hyphens,
    LineBreak,
    WhiteSpaceCollapse,
    TextWrapMode,
    FontSize,
    TouchAction,
    Opacity,
    Position,
    Transform,
    Translate,
    Overflow,
    OverflowX,
    OverflowY,
    /// A geometry property of drawings, by its CSS name.
    Geometry(&'static str),
    /// A property whose computed value is a word or two, by its CSS name.
    Text(&'static str),
}
/// The names of such properties for scripts and in CSS, and what they mean.
const TEXT_PROPERTIES: [(&str, &str, &str); 68] = [
    ("fontStyle", "font-style", "font-style"),
    ("fontWidth", "font-width", "font-width"),
    ("fontStretch", "font-stretch", "font-width"),
    ("fontSynthesis", "font-synthesis", "font-synthesis"),
    ("fontSynthesisWeight", "font-synthesis-weight", "font-synthesis-weight"),
    ("fontSynthesisStyle", "font-synthesis-style", "font-synthesis-style"),
    ("fontSynthesisSmallCaps", "font-synthesis-small-caps", "font-synthesis-small-caps"),
    ("fontSynthesisPosition", "font-synthesis-position", "font-synthesis-position"),
    ("fontFeatureSettings", "font-feature-settings", "font-feature-settings"),
    ("fontVariationSettings", "font-variation-settings", "font-variation-settings"),
    ("fontLanguageOverride", "font-language-override", "font-language-override"),
    ("fontVariant", "font-variant", "font-variant"),
    ("fontVariantLigatures", "font-variant-ligatures", "font-variant-ligatures"),
    ("fontVariantCaps", "font-variant-caps", "font-variant-caps"),
    ("fontVariantAlternates", "font-variant-alternates", "font-variant-alternates"),
    ("fontVariantNumeric", "font-variant-numeric", "font-variant-numeric"),
    ("fontVariantEastAsian", "font-variant-east-asian", "font-variant-east-asian"),
    ("fontVariantPosition", "font-variant-position", "font-variant-position"),
    ("fontKerning", "font-kerning", "font-kerning"),
    ("direction", "direction", "direction"),
    ("unicodeBidi", "unicode-bidi", "unicode-bidi"),
    ("writingMode", "writing-mode", "writing-mode"),
    ("textOrientation", "text-orientation", "text-orientation"),
    ("textCombineUpright", "text-combine-upright", "text-combine-upright"),
    ("whiteSpace", "white-space", "white-space"),
    ("whiteSpaceTrim", "white-space-trim", "white-space-trim"),
    ("textAlign", "text-align", "text-align"),
    ("textAlignAll", "text-align-all", "text-align-all"),
    ("textAlignLast", "text-align-last", "text-align-last"),
    ("textJustify", "text-justify", "text-justify"),
    ("hangingPunctuation", "hanging-punctuation", "hanging-punctuation"),
    ("rubyPosition", "ruby-position", "ruby-position"),
    ("rubyAlign", "ruby-align", "ruby-align"),
    ("rubyMerge", "ruby-merge", "ruby-merge"),
    ("rubyOverhang", "ruby-overhang", "ruby-overhang"),
    ("initialLetter", "initial-letter", "initial-letter"),
    ("initialLetterAlign", "initial-letter-align", "initial-letter-align"),
    ("initialLetterWrap", "initial-letter-wrap", "initial-letter-wrap"),
    ("textDecoration", "text-decoration", "text-decoration"),
    ("textDecorationLine", "text-decoration-line", "text-decoration-line"),
    ("textDecorationStyle", "text-decoration-style", "text-decoration-style"),
    ("textDecorationColor", "text-decoration-color", "text-decoration-color"),
    ("textDecorationThickness", "text-decoration-thickness", "text-decoration-thickness"),
    ("textDecorationSkipInk", "text-decoration-skip-ink", "text-decoration-skip-ink"),
    ("textOverflow", "text-overflow", "text-overflow"),
    ("content", "content", "content"),
    ("contain", "contain", "contain"),
    ("listStyleType", "list-style-type", "list-style-type"),
    ("listStyleImage", "list-style-image", "list-style-image"),
    ("listStylePosition", "list-style-position", "list-style-position"),
    ("markerSide", "marker-side", "marker-side"),
    ("counterReset", "counter-reset", "counter-reset"),
    ("counterIncrement", "counter-increment", "counter-increment"),
    ("counterSet", "counter-set", "counter-set"),
    ("quotes", "quotes", "quotes"),
    ("textShadow", "text-shadow", "text-shadow"),
    ("textEmphasis", "text-emphasis", "text-emphasis"),
    ("textEmphasisStyle", "text-emphasis-style", "text-emphasis-style"),
    ("textEmphasisColor", "text-emphasis-color", "text-emphasis-color"),
    ("textEmphasisPosition", "text-emphasis-position", "text-emphasis-position"),
    ("textUnderlinePosition", "text-underline-position", "text-underline-position"),
    ("textUnderlineOffset", "text-underline-offset", "text-underline-offset"),
    ("textTransform", "text-transform", "text-transform"),
    ("verticalAlign", "vertical-align", "vertical-align"),
    ("baselineSource", "baseline-source", "baseline-source"),
    ("alignmentBaseline", "alignment-baseline", "alignment-baseline"),
    ("baselineShift", "baseline-shift", "baseline-shift"),
    ("dominantBaseline", "dominant-baseline", "dominant-baseline"),
];

/// The geometry of drawings. The size of other elements is a used value,
/// which these do not tell.
const GEOMETRY: [&str; 7] = ["x", "y", "cx", "cy", "r", "rx", "ry"];
const SIZES: [&str; 2] = ["width", "height"];

impl ComputedProperty {
    fn attribute(name: &str) -> Option<Self> {
        match name {
            "fontWeight" | "font-weight" => Some(Self::FontWeight),
            "imageRendering" | "image-rendering" => Some(Self::ImageRendering),
            "objectFit" | "object-fit" => Some(Self::ObjectFit),
            "objectPosition" | "object-position" => Some(Self::ObjectPosition),
            "textIndent" | "text-indent" => Some(Self::TextIndent),
            "lineHeight" | "line-height" => Some(Self::LineHeight),
            "display"=>Some(Self::Display),
            "color"=>Some(Self::Color),
            "visibility"=>Some(Self::Visibility),
            "contentVisibility" | "content-visibility"=>Some(Self::ContentVisibility),
            "pointerEvents" | "pointer-events"=>Some(Self::PointerEvents),
            "cssFloat" | "float"=>Some(Self::Float),
            "clear"=>Some(Self::Clear),
            "zIndex" | "z-index"=>Some(Self::ZIndex),
            "order"=>Some(Self::Order),
            "justifyItems" | "justify-items" => Some(Self::JustifyItems),
            "justifySelf" | "justify-self" => Some(Self::JustifySelf),
            "tabSize" | "tab-size" => Some(Self::TabSize),
            "wordSpacing" | "word-spacing" => Some(Self::WordSpacing),
            "letterSpacing" | "letter-spacing" => Some(Self::LetterSpacing),
            "overflowWrap" | "overflow-wrap" | "wordWrap" | "word-wrap" => Some(Self::OverflowWrap),
            "wordBreak" | "word-break" => Some(Self::WordBreak),
            "hyphens" => Some(Self::Hyphens),
            "lineBreak" | "line-break" => Some(Self::LineBreak),
            "whiteSpaceCollapse" | "white-space-collapse" => Some(Self::WhiteSpaceCollapse),
            "textWrapMode" | "text-wrap-mode" => Some(Self::TextWrapMode),
            "fontSize" | "font-size" => Some(Self::FontSize),
            "touchAction" | "touch-action" => Some(Self::TouchAction),
            "opacity" => Some(Self::Opacity),
            "position" => Some(Self::Position),
            "transform" => Some(Self::Transform),
            "translate" => Some(Self::Translate),
            "overflow" => Some(Self::Overflow),
            "overflowX" | "overflow-x" => Some(Self::OverflowX),
            "overflowY" | "overflow-y" => Some(Self::OverflowY),
            name if GEOMETRY.contains(&name) => GEOMETRY.iter().find(|&&known| known == name).map(|known| Self::Geometry(known)),
            _ => TEXT_PROPERTIES.iter().find(|known| known.0 == name || known.1 == name).map(|known| Self::Text(known.2)),
        }
    }
    fn css_name(name: &str) -> Option<Self> {
        if name.eq_ignore_ascii_case("font-weight") { return Some(Self::FontWeight); }
        if name.eq_ignore_ascii_case("image-rendering") { return Some(Self::ImageRendering); }
        if name.eq_ignore_ascii_case("object-fit") { return Some(Self::ObjectFit); }
        if name.eq_ignore_ascii_case("object-position") { return Some(Self::ObjectPosition); }
        if name.eq_ignore_ascii_case("text-indent") { return Some(Self::TextIndent); }
        if name.eq_ignore_ascii_case("line-height") { return Some(Self::LineHeight); }
        if name.eq_ignore_ascii_case("justify-items") { return Some(Self::JustifyItems); }
        if name.eq_ignore_ascii_case("justify-self") { return Some(Self::JustifySelf); }
        if name.eq_ignore_ascii_case("tab-size") { return Some(Self::TabSize); }
        if name.eq_ignore_ascii_case("word-spacing") { return Some(Self::WordSpacing); }
        if name.eq_ignore_ascii_case("letter-spacing") { return Some(Self::LetterSpacing); }
        if name.eq_ignore_ascii_case("overflow-wrap") || name.eq_ignore_ascii_case("word-wrap") { return Some(Self::OverflowWrap); }
        if name.eq_ignore_ascii_case("word-break") { return Some(Self::WordBreak); }
        if name.eq_ignore_ascii_case("hyphens") { return Some(Self::Hyphens); }
        if name.eq_ignore_ascii_case("line-break") { return Some(Self::LineBreak); }
        if name.eq_ignore_ascii_case("white-space-collapse") { return Some(Self::WhiteSpaceCollapse); }
        if name.eq_ignore_ascii_case("text-wrap-mode") { return Some(Self::TextWrapMode); }
        if name.eq_ignore_ascii_case("content-visibility") { return Some(Self::ContentVisibility); }
        if name.eq_ignore_ascii_case("order"){Some(Self::Order)}else if name.eq_ignore_ascii_case("z-index"){Some(Self::ZIndex)}else if name.eq_ignore_ascii_case("visibility"){Some(Self::Visibility)}else if name.eq_ignore_ascii_case("pointer-events"){Some(Self::PointerEvents)}else if name.eq_ignore_ascii_case("float"){Some(Self::Float)}else if name.eq_ignore_ascii_case("clear"){Some(Self::Clear)}else if name.eq_ignore_ascii_case("display"){Some(Self::Display)}else if name.eq_ignore_ascii_case("color"){Some(Self::Color)}else if name.eq_ignore_ascii_case("font-size") {
            Some(Self::FontSize)
        } else if name.eq_ignore_ascii_case("touch-action") {
            Some(Self::TouchAction)
        } else if name.eq_ignore_ascii_case("opacity") {
            Some(Self::Opacity)
        } else if name.eq_ignore_ascii_case("position") {
            Some(Self::Position)
        } else if name.eq_ignore_ascii_case("translate") {
            Some(Self::Translate)
        } else if name.eq_ignore_ascii_case("transform") {
            Some(Self::Transform)
        } else if name.eq_ignore_ascii_case("overflow") {
            Some(Self::Overflow)
        } else if name.eq_ignore_ascii_case("overflow-x") {
            Some(Self::OverflowX)
        } else if name.eq_ignore_ascii_case("overflow-y") {
            Some(Self::OverflowY)
        } else {
            if let Some(known) = GEOMETRY.iter().find(|known| known.eq_ignore_ascii_case(name)) { return Some(Self::Geometry(known)); }
            TEXT_PROPERTIES.iter().find(|known| known.1.eq_ignore_ascii_case(name)).map(|known| Self::Text(known.2))
        }
    }
}

pub(super) fn attribute_member(name: &str) -> bool {
    matches!(name, "parentRule" | "cssText") || ComputedProperty::attribute(name).is_some()
}

impl Bridge<'_> {
    pub(super) fn computed_style_owner(&self, handle: u32) -> Option<u32> {
        index(handle)
            .and_then(|index| self.state.computed_styles.get(index))
            .map(|style| style.owner)
    }
    pub(super) fn computed_style_receiver(&self, handle: u32) -> bool {
        self.computed_style_owner(handle).is_some()
    }

    pub(super) fn validate_computed_target(
        &self,
        value: Option<&Value>,
    ) -> Result<usize, (&'static str, String)> {
        let Some(Value::Host(handle)) = value else {
            return Err((
                "TypeError",
                "getComputedStyle requires a genuine Element.".into(),
            ));
        };
        if self.is_frame_handle(*handle) {
            if let Some(owner) = self.frame_instance_window(*handle) {
                self.frame_window_access(Some(WINDOW), owner)
                    .map_err(|message| ("SecurityError", message))?;
            }
            return if self.frame_element_sibling_receiver(*handle) {
                Err((
                    "NotSupportedError",
                    "Computed style for child Elements has no renderer binding.".into(),
                ))
            } else {
                Err((
                    "TypeError",
                    "getComputedStyle requires a genuine Element.".into(),
                ))
            };
        }
        if !self.attr_element_receiver(*handle) {
            return Err((
                "TypeError",
                "getComputedStyle requires a genuine accessible Element.".into(),
            ));
        }
        Ok(node_index(*handle).unwrap())
    }

    pub(super) fn validate_computed_call(
        &self,
        object: u32,
        method: &str,
        args: &[Value],
    ) -> Result<(), (&'static str, String)> {
        if object == WINDOW && method == "getComputedStyle" {
            self.validate_computed_target(args.first())?;
            if args.get(1).is_some_and(|value| match value {
                Value::Null | Value::Undefined => false,
                Value::String(text) => text.starts_with(':'),
                Value::StringUnits(units) => units.first() == Some(&u16::from(b':')),
                _ => true,
            }) {
                return Err((
                    "NotSupportedError",
                    "Computed pseudo-element style is not implemented.".into(),
                ));
            }
        } else if index(object).is_some() {
            if !self.computed_style_receiver(object) {
                return Err((
                    "TypeError",
                    "Computed declaration receiver is unavailable.".into(),
                ));
            }
            if matches!(method, "setProperty" | "removeProperty") {
                return Err((
                    "NoModificationAllowedError",
                    "Computed style declarations are read-only.".into(),
                ));
            }
        }
        Ok(())
    }

    pub(super) fn create_computed_style(&mut self, args: &[Value]) -> Result<Value, String> {
        self.validate_computed_call(WINDOW, "getComputedStyle", args)
            .map_err(|(_, message)| message)?;
        let node = self
            .validate_computed_target(args.first())
            .map_err(|(_, message)| message)?;
        // Recheck physical connection after observable pseudo argument conversion.
        self.state.rebuild(self.doc)?;
        let length = self.state.computed_styles.len();
        let handle = u32::try_from(length)
            .ok()
            .and_then(|index| BASE.checked_add(index))
            .filter(|&handle| handle < END)
            .ok_or("Computed declaration identity space exhausted.")?;
        self.state.work(1)?;
        let available=self.state.retained_limit.saturating_sub(self.state.retained);
        let (replacement,added)=retained_storage::grow(&self.state.computed_styles,1,available)?;
        let copied=if replacement.is_some(){length}else{0};
        self.state.copies(copied.checked_add(1).and_then(|records|records.checked_mul(size_of::<Declaration>())).ok_or("Computed declaration copy accounting overflow.")?)?;
        if let Some(mut next)=replacement{next.append(&mut self.state.computed_styles);self.state.computed_styles=next;}
        self.state.retained+=added;
        self.state.computed_styles.push(Declaration {
            node,
            owner: WINDOW,
        });
        Ok(Value::Host(handle))
    }

    pub(super) fn computed_property_priority(&mut self, object: u32, args: &[Value]) -> Result<Value, String> {
        self.computed_declaration_node(object)?;
        let Some(Value::String(_) | Value::StringUnits(_)) = args.first() else { return Err("getPropertyPriority requires runtime CSSOMString conversion.".into()); };
        // Resolved declarations have no specified important flags.
        self.string("")
    }

    pub(super) fn computed_property_value(
        &mut self,
        object: u32,
        args: &[Value],
    ) -> Result<Value, String> {
        let node = self.computed_declaration_node(object)?;
        let name = &*self.css_argument(args, "getPropertyValue requires runtime DOMString conversion.")?;
        if name.is_empty() {
            return Ok(Value::String(String::new()));
        }
        if let Some(property) = ComputedProperty::css_name(name).or_else(|| self.drawn_size(node, &name.to_ascii_lowercase())) {
            self.state.work(name.len() + 1)?;
            return self.computed_value(node, property);
        }
        self.state.work(
            name.len()
                .checked_add(1)
                .ok_or("Computed name work overflow.")?,
        )?;
        if !crate::css::custom_property_name(name) {
            return self.string("");
        }
        // CSSOM's declaration list is empty for a disconnected Element. The
        // retained handle remains live, so a later reconnection reads anew.
        if !self.computed_node_connected(node)? {
            return Ok(Value::String(String::new()));
        }
        let geometry = self
            .state
            .geometry
            .as_mut()
            .ok_or("Computed style requires the actual document renderer.")?;
        geometry
            .computed_custom_property(
                self.doc,
                self.forms,
                node,
                name,
                &mut self.state.host_work,
                &mut self.state.copy_work,
            )
            .map(|value| Value::String(value.unwrap_or_default()))
    }

    fn computed_declaration_node(&self, object: u32) -> Result<usize, String> {
        let style = index(object)
            .and_then(|index| self.state.computed_styles.get(index))
            .ok_or("Invalid computed declaration receiver.")?;
        if style.owner != WINDOW {
            return Err("Computed declaration owner is unavailable.".into());
        }
        Ok(style.node)
    }

    fn computed_node_connected(&mut self, node: usize) -> Result<bool, String> {
        self.state.rebuild(self.doc)?;
        if !self.attr_element_receiver(node_handle(node)) {
            return Err("Computed declaration Element is inert or unavailable.".into());
        }
        Ok(self.doc.nodes.connected(node))
    }

    pub(super) fn canvas_current_color(&mut self, node: usize) -> Result<Option<u32>, String> {
        self.state.work(1)?;
        if !crate::html_canvas::element(self.doc, node) {
            return Err("Canvas foreground requires a genuine HTML canvas.".into());
        }
        if !self.computed_node_connected(node)? {
            // A detached HTML canvas resolves currentColor to opaque black.
            return Ok(Some(0xff00_0000));
        }
        let snapshot = self.state.geometry.as_mut()
            .ok_or("Canvas foreground requires the actual document renderer.")?
            .computed_snapshot(self.doc, self.forms, &mut self.state.host_work, &mut self.state.copy_work)?;
        let color = snapshot.canvas_foreground(node)
            .map_err(|_| "Canvas foreground unavailable within the CSS cascade limits.")?;
        Ok(color.map(|rgb| 0xff00_0000 | rgb))
    }

    pub(super) fn computed_style_get(&mut self, object: u32, name: &str) -> Result<Value, String> {
        let node = self.computed_declaration_node(object)?;
        if matches!(name, "parentRule" | "cssText") {
            self.state.work(1)?;
            return Ok(if name == "parentRule" { Value::Null } else { Value::String(String::new()) });
        }
        let Some(property) = ComputedProperty::attribute(name).or_else(|| self.drawn_size(node, name)) else {
            // Missing JS members differ from getPropertyValue's empty CSS string.
            self.state.work(name.len().checked_add(1).ok_or("Computed name work overflow.")?)?;
            return Ok(Value::Undefined);
        };
        self.computed_value(node, property)
    }

    /// The width or height of an element for a drawing. It has no box, so the
    /// computed value is the resolved one.
    /// https://drafts.csswg.org/cssom/#resolved-values
    fn drawn_size(&self, node: usize, name: &str) -> Option<ComputedProperty> {
        let size = SIZES.iter().find(|&&known| known == name)?;
        let inside = self.doc.nodes[node].namespace == crate::html::Namespace::Svg && self.doc.drawing_root(node) != Some(node);
        inside.then_some(ComputedProperty::Geometry(size))
    }

    fn computed_value(
        &mut self,
        node: usize,
        property: ComputedProperty,
    ) -> Result<Value, String> {
        self.state.work(1)?;
        if !self.computed_node_connected(node)? {
            return Ok(Value::String(String::new()));
        }
        if matches!(property, ComputedProperty::Transform) {
            return self.computed_transform_value(node);
        }
        let geometry=self.state.geometry.as_mut().ok_or("Computed style requires the actual document renderer.")?;
        let snapshot=if matches!(property,ComputedProperty::Text(_)|ComputedProperty::FontWeight|ComputedProperty::ImageRendering|ComputedProperty::TextIndent|ComputedProperty::LineHeight|ComputedProperty::ObjectPosition|ComputedProperty::ObjectFit|ComputedProperty::Display|ComputedProperty::Color|ComputedProperty::Visibility|ComputedProperty::ContentVisibility|ComputedProperty::PointerEvents|ComputedProperty::Float|ComputedProperty::Clear|ComputedProperty::ZIndex|ComputedProperty::Order|ComputedProperty::JustifyItems|ComputedProperty::JustifySelf|ComputedProperty::TabSize|ComputedProperty::WordSpacing|ComputedProperty::LetterSpacing|ComputedProperty::OverflowWrap|ComputedProperty::WordBreak|ComputedProperty::Hyphens|ComputedProperty::LineBreak|ComputedProperty::WhiteSpaceCollapse|ComputedProperty::TextWrapMode){geometry.presentation_snapshot(self.doc,self.forms,&mut self.state.host_work,&mut self.state.copy_work)?}else{geometry.computed_snapshot(self.doc,self.forms,&mut self.state.host_work,&mut self.state.copy_work)?};
        if let ComputedProperty::Geometry(name) = property {
            let own = snapshot.read_svg_geometry(node).map_err(|_| "Computed geometry unavailable within CSS cascade limits.")?;
            let text = crate::image::SvgStyle::geometry_text(own, name)?;
            self.state.work(64)?;
            self.state.copies(text.len())?;
            return Ok(Value::String(text));
        }
        if matches!(property,ComputedProperty::Text(_)|ComputedProperty::FontWeight|ComputedProperty::ImageRendering|ComputedProperty::TextIndent|ComputedProperty::LineHeight|ComputedProperty::ObjectPosition|ComputedProperty::ObjectFit|ComputedProperty::Display|ComputedProperty::Color|ComputedProperty::Visibility|ComputedProperty::ContentVisibility|ComputedProperty::PointerEvents|ComputedProperty::Float|ComputedProperty::Clear|ComputedProperty::ZIndex|ComputedProperty::Order|ComputedProperty::JustifyItems|ComputedProperty::JustifySelf|ComputedProperty::TabSize|ComputedProperty::WordSpacing|ComputedProperty::LetterSpacing|ComputedProperty::OverflowWrap|ComputedProperty::WordBreak|ComputedProperty::Hyphens|ComputedProperty::LineBreak|ComputedProperty::WhiteSpaceCollapse|ComputedProperty::TextWrapMode){
            let Some(presentation)=snapshot.read_presentation(node).map_err(|_|"Computed presentation unavailable within CSS cascade limits.")?else{return Ok(Value::String(String::new()));};
            if let ComputedProperty::Text(name)=property {
                self.state.work(64)?;
                let text=presentation.text(name).unwrap_or_default();
                self.state.copies(text.len())?;
                return Ok(Value::String(text));
            }
            if matches!(property,ComputedProperty::FontWeight){
                self.state.work(8)?;
                let mut text=transform::NumberText::new();
                std::fmt::write(&mut text,format_args!("{}",presentation.font_weight)).map_err(|_|"Computed font-weight serialization overflow.")?;
                self.state.copies(text.text().len())?;
                let mut result=String::new();result.try_reserve_exact(text.text().len()).map_err(|_|"Computed font-weight reservation failed.")?;
                result.push_str(text.text());return Ok(Value::String(result));
            }
            if matches!(property,ComputedProperty::ObjectPosition){
                self.state.work(128)?;
                let text=object_position_text(presentation.object_position)?;
                self.state.copies(text.text().len())?;
                let mut result=String::new();result.try_reserve_exact(text.text().len()).map_err(|_|"Computed object-position reservation failed.")?;
                result.push_str(text.text());return Ok(Value::String(result));
            }
            if matches!(property,ComputedProperty::TextIndent){
                self.state.work(128)?;
                let text=text_indent_text(presentation.text_indent)?;
                self.state.copies(text.text().len())?;
                let mut result=String::new();result.try_reserve_exact(text.text().len()).map_err(|_|"Computed text-indent reservation failed.")?;
                result.push_str(text.text());return Ok(Value::String(result));
            }
            if matches!(property,ComputedProperty::LineHeight){
                self.state.work(64)?;
                let text=line_height_text(presentation.line_height)?;
                self.state.copies(text.text().len())?;
                let mut result=String::new();result.try_reserve_exact(text.text().len()).map_err(|_|"Computed line-height reservation failed.")?;
                result.push_str(text.text());return Ok(Value::String(result));
            }
            if matches!(property,ComputedProperty::TabSize){
                self.state.work(64)?;
                let text=tab_size_text(presentation.tab_size)?;
                self.state.copies(text.text().len())?;
                let mut value=String::new();value.try_reserve_exact(text.text().len()).map_err(|_|"Computed tab-size serialization reservation failed.")?;value.push_str(text.text());return Ok(Value::String(value));
            }
            if matches!(property,ComputedProperty::WordSpacing|ComputedProperty::LetterSpacing){
                self.state.work(64)?;
                let letter=matches!(property,ComputedProperty::LetterSpacing);
                let text=spacing_text(if letter{presentation.letter_spacing}else{presentation.word_spacing},letter)?;
                self.state.copies(text.text().len())?;
                let mut value=String::new();value.try_reserve_exact(text.text().len()).map_err(|_|"Computed spacing serialization reservation failed.")?;value.push_str(text.text());return Ok(Value::String(value));
            }
            let keyword=match property{ComputedProperty::ImageRendering=>Some(presentation.image_rendering.text()),ComputedProperty::ObjectFit=>Some(presentation.object_fit.text()),ComputedProperty::Display=>Some(presentation.display),ComputedProperty::Visibility=>Some(if presentation.visible{"visible"}else{"hidden"}),ComputedProperty::ContentVisibility=>Some(if presentation.skip_contents{"hidden"}else{"visible"}),ComputedProperty::PointerEvents=>Some(presentation.pointer_events.text()),ComputedProperty::Float=>Some(presentation.float.text()),ComputedProperty::Clear=>Some(presentation.clear.text()),ComputedProperty::ZIndex=>Some(presentation.z_index.as_ref().map_or("auto",|value|value.text())),ComputedProperty::Order=>Some(presentation.order.text()),ComputedProperty::JustifyItems=>Some(presentation.justify_items.as_css().ok_or("Computed justify-items winner is unavailable.")?),ComputedProperty::JustifySelf=>Some(presentation.justify_self.as_css().ok_or("Computed justify-self winner is unavailable.")?),ComputedProperty::OverflowWrap=>Some(presentation.overflow_wrap.text()),ComputedProperty::WordBreak=>Some(presentation.word_break.text()),ComputedProperty::Hyphens=>Some(presentation.hyphens.text()),ComputedProperty::LineBreak=>Some(presentation.line_break.text()),ComputedProperty::WhiteSpaceCollapse=>Some(crate::css::whitespace_components(presentation.white_space).0),ComputedProperty::TextWrapMode=>Some(crate::css::whitespace_components(presentation.white_space).1),_=>None};
            if let Some(text)=keyword{self.state.copies(text.len())?;let mut value=String::new();value.try_reserve_exact(text.len()).map_err(|_|"Computed display serialization reservation failed.")?;value.push_str(text);return Ok(Value::String(value));}
            self.state.work(64)?;let mut text=transform::NumberText::new();let color=presentation.color;
            std::fmt::write(&mut text,format_args!("rgb({}, {}, {})",(color>>16)&255,(color>>8)&255,color&255)).map_err(|_|"Computed color serialization overflow.")?;
            self.state.copies(text.text().len())?;let mut result=String::new();result.try_reserve_exact(text.text().len()).map_err(|_|"Computed color serialization reservation failed.")?;result.push_str(text.text());return Ok(Value::String(result));
        }
        if matches!(property, ComputedProperty::Translate) {
            let value = snapshot.read_translate(node).map_err(|_| "Computed translate unavailable within CSS cascade limits.")?;
            let calculated = matches!(&value, Some(crate::css::Transform::Translate { x, y })
                if matches!(x, crate::css::Length::Calc(_)) || matches!(y, crate::css::Length::Calc(_)));
            self.state.work(if calculated { 256 } else { 128 })?;
            // Prepay the computed pair's bounded px/percentage serialization.
            self.state.copies(if calculated { 512 } else { 256 })?;
            let text = match value {
                None => String::new(),
                Some(crate::css::Transform::None) => "none".to_owned(),
                Some(crate::css::Transform::Translate { x, y }) => crate::css::individual_translate_text(x, y),
                Some(crate::css::Transform::TranslateSum { .. }) => return Err("Individual translate cannot be a transform list.".into()),
            };
            return Ok(Value::String(text));
        }
        if matches!(property, ComputedProperty::FontSize) {
            let Some(size)=snapshot.read_font_size(node).map_err(|_|"Computed font-size unavailable within CSS cascade limits.")? else {return Ok(Value::String(String::new()));};
            if !size.is_finite() {return Err("Computed font-size is not finite.".into());}
            self.state.work(64)?;
            let mut text=transform::NumberText::new();
            std::fmt::write(&mut text,format_args!("{size}px")).map_err(|_|"Computed font-size serialization overflow.")?;
            self.state.copies(text.text().len())?;
            let mut result=String::new();result.try_reserve_exact(text.text().len()).map_err(|_|"Computed font-size reservation failed.")?;result.push_str(text.text());return Ok(Value::String(result));
        }
        if matches!(property, ComputedProperty::Opacity) {
            let Some(opacity) = snapshot.read_opacity(node)
                .map_err(|_| "Computed opacity unavailable within the CSS cascade limits.")?
            else { return Ok(Value::String(String::new())); };
            self.state.work(8)?;
            let (bytes, length) = crate::css::serialize_opacity(opacity)
                .ok_or("Computed opacity is not a finite scalar.")?;
            self.state.copies(length)?;
            let mut result = String::new();
            result.try_reserve_exact(length).map_err(|_| "Computed opacity string reservation failed.")?;
            result.push_str(std::str::from_utf8(&bytes[..length]).expect("opacity serialization is ASCII"));
            return Ok(Value::String(result));
        }
        let (first, second) = match property {
            ComputedProperty::FontWeight|ComputedProperty::ImageRendering|ComputedProperty::TextIndent|ComputedProperty::LineHeight|ComputedProperty::ObjectPosition|ComputedProperty::ObjectFit|ComputedProperty::Display|ComputedProperty::Color|ComputedProperty::Visibility|ComputedProperty::ContentVisibility|ComputedProperty::PointerEvents|ComputedProperty::Float|ComputedProperty::Clear|ComputedProperty::ZIndex|ComputedProperty::Order|ComputedProperty::JustifyItems|ComputedProperty::JustifySelf|ComputedProperty::TabSize|ComputedProperty::WordSpacing|ComputedProperty::LetterSpacing|ComputedProperty::OverflowWrap|ComputedProperty::WordBreak|ComputedProperty::Hyphens|ComputedProperty::LineBreak|ComputedProperty::WhiteSpaceCollapse|ComputedProperty::TextWrapMode=>unreachable!("presentation has dedicated native serialization"),
            ComputedProperty::Text(_) | ComputedProperty::Geometry(_) => unreachable!("these values were given above"),
            ComputedProperty::FontSize => unreachable!("font-size uses actual native pixel serialization"),
            ComputedProperty::TouchAction => {
                let value=snapshot.read_touch_action(node).map_err(|_|"Computed touch-action unavailable within CSS cascade limits.")?;
                (value.map_or("",|value|value.as_str()),None)
            }
            ComputedProperty::Opacity => unreachable!("opacity uses number serialization"),
            ComputedProperty::Translate => unreachable!("translate retains computed lengths and percentages"),
            ComputedProperty::Transform => unreachable!("transform serialization uses actual resolved geometry"),
            ComputedProperty::Position => {
                let position = snapshot.read_position(node)
                    .map_err(|_| "Computed position unavailable within the CSS cascade limits.")?;
                (position.map_or("", |value| value.as_str()), None)
            }
            ComputedProperty::Overflow | ComputedProperty::OverflowX | ComputedProperty::OverflowY => {
                let Some(pair) = snapshot.read_overflow(node)
                    .map_err(|_| "Computed overflow unavailable within the CSS cascade limits.")?
                else { return Ok(Value::String(String::new())); };
                let (x, y) = (pair.x.as_css(), pair.y.as_css());
                let first = if matches!(property, ComputedProperty::OverflowY) { y } else { x };
                let second = (matches!(property, ComputedProperty::Overflow) && x != y).then_some(y);
                (first, second)
            }
        };
        // The cascade returns finite keywords. Charge the complete CSSOM
        // serialization before allocating the string.
        let bytes = first.len() + second.map_or(0, |value| 1 + value.len());
        self.state.copies(bytes)?;
        let mut value = String::new();
        value
            .try_reserve_exact(bytes)
            .map_err(|_| "Computed style string reservation failed.")?;
        value.push_str(first);
        if let Some(second) = second {
            value.push(' ');
            value.push_str(second);
        }
        Ok(Value::String(value))
    }
}

#[cfg(test)]
#[path="script_computed_storage_tests.rs"]
mod storage_tests;


fn spacing_text(value:Option<f32>,letter:bool)->Result<transform::NumberText,String>{
    let number=value.filter(|value|value.is_finite()).ok_or("Computed spacing source is unavailable within CSS cascade limits.")?;
    let mut text=transform::NumberText::new();
    if letter&&number==0.0 {
        std::fmt::write(&mut text,format_args!("normal")).map_err(|_|"Computed spacing serialization overflow.")?;
    }else{
        let number=if number==0.0{0.0}else{number};
        std::fmt::write(&mut text,format_args!("{number}px")).map_err(|_|"Computed spacing serialization overflow.")?;
    }
    Ok(text)
}

fn line_height_text(value:Option<crate::css::LineHeight>)->Result<transform::NumberText,String>{
    use crate::css::{LineHeight,Length};
    let mut text=transform::NumberText::new();
    match value {
        Some(LineHeight::Normal)=>std::fmt::write(&mut text,format_args!("normal")),
        Some(LineHeight::Length(Length::Px(value))) if value.is_finite()&&value>=0.0=>{
            let value=if value==0.0{0.0}else{value};
            std::fmt::write(&mut text,format_args!("{value}px"))
        },
        _=>return Err("Computed line-height source is unavailable within CSS cascade limits.".into()),
    }.map_err(|_|"Computed line-height serialization overflow.")?;
    Ok(text)
}
#[cfg(test)]
#[path="script_computed_line_height_tests.rs"]
mod line_height_tests;

fn tab_size_text(value:Option<crate::css::TabSize>)->Result<transform::NumberText,String>{
    let value=value.ok_or("Computed tab-size source is unavailable within CSS cascade limits.")?;
    let (number,unit)=match value{
        crate::css::TabSize::Spaces(number)=>(number,""),
        crate::css::TabSize::Length(crate::css::Length::Px(number))=>(number,"px"),
        _=>return Err("Computed tab-size requires an actual resolved absolute length.".into()),
    };
    if !number.is_finite()||number<0.0{return Err("Computed tab-size is not a finite nonnegative value.".into());}
    let number=if number==0.0{0.0}else{number};
    let mut text=transform::NumberText::new();
    std::fmt::write(&mut text,format_args!("{number}{unit}")).map_err(|_|"Computed tab-size serialization overflow.")?;
    Ok(text)
}
#[cfg(test)]
#[path="script_computed_tab_size_tests.rs"]
mod tab_size_tests;

#[cfg(test)]
#[path="script_computed_white_space_tests.rs"]
mod white_space_tests;

#[cfg(test)]
#[path = "script_computed_pseudo_input_tests.rs"]
mod computed_pseudo_input_tests;

#[cfg(test)]
#[path="script_computed_spacing_tests.rs"]
mod spacing_tests;

#[cfg(test)]
#[path="script_css_overflow_wrap_tests.rs"]
mod overflow_wrap_tests;
#[cfg(test)]
#[path="script_css_word_break_tests.rs"]
mod word_break_tests;

#[cfg(test)]
#[path="script_computed_object_fit_tests.rs"]
mod object_fit_tests;

fn object_position_text(axes:[Option<(f32,f32)>;2])->Result<transform::NumberText,String>{
    use std::fmt::Write;
    let mut text=transform::NumberText::new();
    for (index,axis) in axes.into_iter().enumerate(){
        let (pixels,percent)=axis.ok_or("Computed object-position source unavailable.")?;
        if !pixels.is_finite()||!percent.is_finite(){return Err("Computed object-position is not finite.".into());}
        let pixels=if pixels==0.0{0.0}else{pixels};let percent=if percent==0.0{0.0}else{percent};
        let result=if index==1{text.write_char(' ')}else{Ok(())};result.map_err(|_|"Computed object-position serialization overflow.")?;
        let result=if pixels==0.0{write!(&mut text,"{percent}%")}else if percent==0.0{write!(&mut text,"{pixels}px")}else if pixels<0.0{write!(&mut text,"calc({percent}% - {}px)",-pixels)}else{write!(&mut text,"calc({percent}% + {pixels}px)")};
        result.map_err(|_|"Computed object-position serialization overflow.")?;
    }
    Ok(text)
}
#[cfg(test)]
#[path="script_computed_object_position_tests.rs"]
mod object_position_tests;

fn text_indent_text(value:Option<crate::css::TextIndent>)->Result<transform::NumberText,String>{
    use std::fmt::Write;
    let value=value.ok_or("Computed text-indent source unavailable.")?;
    let (pixels,percent)=match value.length {
        crate::css::Length::Px(number)=>(number,None),
        crate::css::Length::Percent(number)=>(0.0,Some(number)),
        crate::css::Length::Calc(value) if value.coefficients[2..].iter().all(|number|*number==0.0)=>(value.coefficients[0],value.percentage.then_some(value.coefficients[1])),
        _=>return Err("Computed text-indent length unavailable.".into()),
    };
    if !pixels.is_finite()||percent.is_some_and(|number|!number.is_finite()){return Err("Computed text-indent is not finite.".into());}
    let pixels=if pixels==0.0{0.0}else{pixels};let percent=percent.map(|number|if number==0.0{0.0}else{number});
    let mut text=transform::NumberText::new();
    let result=match percent {
        None=>write!(&mut text,"{pixels}px"),
        Some(percent) if pixels==0.0=>write!(&mut text,"{percent}%"),
        Some(percent) if pixels<0.0=>write!(&mut text,"calc({percent}% - {}px)",-pixels),
        Some(percent)=>write!(&mut text,"calc({percent}% + {pixels}px)"),
    };
    result.map_err(|_|"Computed text-indent serialization overflow.")?;
    if value.hanging{text.write_str(" hanging").map_err(|_|"Computed text-indent serialization overflow.")?;}
    if value.each_line{text.write_str(" each-line").map_err(|_|"Computed text-indent serialization overflow.")?;}
    Ok(text)
}
#[cfg(test)]
#[path="script_computed_text_indent_tests.rs"]
mod text_indent_tests;

#[cfg(test)]
#[path = "script_computed_image_rendering_tests.rs"]
mod image_rendering_tests;

#[cfg(test)]
#[path = "script_computed_font_weight_tests.rs"]
mod font_weight_tests;
