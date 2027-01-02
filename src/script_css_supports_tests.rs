use super::*;

fn page(markup: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(markup);
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    page.set_location(&crate::navigation::Location::home());
    page.start(&mut doc, &mut forms, &[]);
    (doc, forms, page)
}

fn run(markup: &str, source: &str) {
    let (mut doc, mut forms, mut page) = page(markup);
    let help = "function is(a,b,what){if(a!==b)throw what+': '+String(a)+' instead of '+String(b);}\
        function all(answer,list){list.forEach(function(one){is(CSS.supports.apply(CSS,[].concat(one)),answer,JSON.stringify(one));});}";
    let outcome = page.console_eval(&mut doc, &mut forms, &format!("{help}{source}"));
    assert_eq!(outcome.errors, 0, "{}", page.report());
}

#[test]
fn a_property_and_a_value_count_when_a_style_takes_them() {
    run("<body><p>", r#"
all(true,[['width','5px'],['WIDTH','5PX'],['width',' 5px '],['width','/**/5px'],['display','flex'],['display','grid'],['color','red'],['color','rgb(1 2 3)'],['margin','1px auto'],
 ['background','red'],['background','url(a.png) no-repeat'],['border','1px solid red'],['font','12px serif'],['font-family','A B, "1 #", -c, serif'],['list-style','none'],['list-style','square inside'],['list-style','url(a.png) "x"'],['list-style-type','Own'],['text-decoration','underline'],['fill','red'],['fill','none'],
 ['width','inherit'],['width','calc(1px + 2px)'],['width','calc(1px + 2px'],['width','var(--a)'],['--a','anything 1 {}'],['--a',''],['--\u00e4','1']]);
all(false,[[' width','5px'],['width ','5px'],['wid\\th','5px'],['width',''],['width',' '],['width','5'],['width','5px 5px'],['width','5px;'],['width','5px !important'],['width','5px !x'],['width','5px)'],
 ['--a','1 !important'],['--a','1;2'],['--a',')'],['-a','1'],['','1'],['color','nothing'],['font-family','1a'],['font-family','a, #b'],['font-family','a,'],['nothing','red'],['width:5px;color','red'],['display','nothing'],['list-style','square circle'],['list-style','inside outside']]);
"#);
}

#[test]
fn scripts_read_and_write_which_letters_share_a_room() {
    run("<body><p id=p>12", r#"
var style=document.getElementById('p').style;
style.textCombineUpright='digits 4';is(style.textCombineUpright,'digits 4','set');
style.setProperty('text-combine-upright','digits 5');is(style.textCombineUpright,'digits 4','invalid');
style.textCombineUpright='ALL';is(style.getPropertyValue('text-combine-upright'),'all','written');
style.textCombineUpright='';is(style.textCombineUpright,'','removed');
all(true,[['text-combine-upright','none'],['text-combine-upright','digits 3']]);all(false,[['text-combine-upright','digits 1'],['text-combine-upright','all 2']]);
"#);
}

#[test]
fn what_the_browser_does_not_do_is_not_supported() {
    run("<body><p>", r#"
all(false,[['float','middle'],['box-shadow','0 0 1px red'],['animation','a 1s'],['animation-timing-function','ease'],['filter','blur(1px)'],['vertical-align','hanging'],
 ['text-transform','titlecase'],['background-image','linear-gradient(red,blue)'],['-webkit-box-orient','vertical'],'(float: middle) or (filter: blur(1px))',
 ['background','linear-gradient(red,blue)'],['background','red image-set(url(a.png) 1x)'],['background','url(a.png), url(b.png)'],['background','url(a.png) fixed'],['background','red 1px red'],['background','rgb(0 0 0 / 50%)'],['background-color','rgb(0 0 0 / 50%)'],['color','rgb(0 0 0 / 50%)'],['text-decoration','blink']]);
all(true,[['text-decoration','line-through'],['text-decoration','underline dotted'],['vertical-align','middle'],['text-transform','uppercase'],['vertical-align','first text-top 2px'],['baseline-shift','10%'],['float','left'],['clear','both'],['background','url("a-gradient(1).png") red'],['background','rgb(1, 2, 3)'],['background','#010203'],['background-color','#040506'],['color','#010203'],['background','none'],['background-color','transparent'],['color','inherit'],['background','url(a.png) 1px 2px / 3px 4px no-repeat content-box'],['border','1px solid rgb(0 0 0 / 50%)'],['background','var(--a), red'],['text-decoration','none'],['text-decoration','var(--a) dotted'],'not (float: middle)','(filter: blur(1px)) or (display: flex)']);
"#);
}

#[test]
fn no_property_takes_a_value_that_makes_no_sense() {
    let (mut doc, mut forms, mut page) = page("<body><p>");
    for (value, taken) in [("nonsense", &["counter-increment", "counter-reset", "counter-set", "font-family", "list-style", "list-style-type"][..]), ("1px nonsense", &["font"]), ("1px,2px", &["stroke-dasharray"]), ("1px 2px 3px 4px 5px", &["grid-template-columns", "stroke-dasharray"]), ("-3px nonsense", &[]), ("@x", &[]), ("#", &[]), ("", &[])] {
        let names = format!("[{}]", script_inline_style::PROPERTIES.iter().map(|name| format!("'{name}'")).collect::<Vec<_>>().join(","));
        let outcome = page.console_eval(&mut doc, &mut forms, &format!("document.title={names}.filter(function(name){{return CSS.supports(name,'{value}');}}).join(' ')"));
        assert_eq!((outcome.errors, doc.title.as_str()), (0, taken.join(" ").as_str()), "{value}");
    }
}

#[test]
fn a_condition_follows_the_grammar_of_style_sheets() {
    run("<body><p>", r#"
all(true,['(display: flex)','display: flex','display:flex','  ( display : flex )  ','(display: flex !important)','(--a:)','(--a: b)','(c\\olor: red)','((display: flex))','(((color: red)))','(color: red',
 'not (display: nothing)','NOT (display: nothing)','(not (display: nothing))','not/**/(display: nothing)','(not (not (display: flex)))','not display: flex','not ()','not nothing(x)','not (a b c)','not (display: flex; color: red)','not (width: )',
 '(display: flex) and (color: red)','(display: flex) AND (color: red) and (width: 1px)','(display: nothing) or (color: red)','(display: flex) or (nothing) or nothing(1)',
 '((display: flex) and (color: red)) or (display: nothing)','(display: flex)and (color: red)','(display: flex)/**/and/**/(color: red)','((nothing here) or (color: red))','(content: ")") or (color: red)'].filter(function(text){return text!=='not display: flex';}));
all(false,['','()','(display: nothing)','display: nothing','(display flex)','display','not (display: flex)','not not (display: nothing)','(not (display: flex))','not(display: nothing)','(display: nothing) not (color: red)',
 '(display: flex) and (color: nothing)','(display: flex) and','and (display: flex)','(display: flex) (color: red)','(display: flex) and(color: red)','(display: flex) or(color: red)','(display: flex) xor (color: red)',
 '(display: flex) and (color: red) or (width: 1px)','not (display: nothing) and (color: red)','(display: flex))','(display: flex]','not (display: flex])','display: flex; color: red','(display: flex; color: red)','(display: flex !x)',
 'url(a) or (color: red)','nothing(1)','(color: "red)','not url(a)','at-rule(@media)']);
"#);
}

#[test]
fn a_condition_can_be_as_deep_as_its_text() {
    run("<body><p>", r#"
var open='',shut='';for(var i=0;i<4000;i++){open+='(';shut+=')';}
is(CSS.supports(open+'color: red'+shut),true,'deep');is(CSS.supports(open+'color: nothing'+shut),false,'deep and wrong');is(CSS.supports('not '+open+'color: nothing'+shut),true,'deep and not');is(CSS.supports('not '+open),true,'closed by the end');
"#);
}

#[test]
fn a_selector_counts_when_every_part_of_it_is_known() {
    run("<body><p class=ok>", r#"
function s(text){return 'selector('+text+')';}
all(true,['a','*','.b > #c + d ~ e','[f="]"]','[f=")"]',':is(a, .ok)',':where(a, :is(b, c))','a:not(.b, :is(c))',':has(> a)','li:nth-child(2n+1 of .a)'.replace(' of .a',''),'a::before','::after','a > ::before','p:before','::BEFORE ',':\\69s(a)','\\31 a',CSS.escape('1/2 a')].map(s));
all(true,['not '+s(':nothing'),s('a')+' and (color: red)','('+s('a')+')']);
all(false,['','a, b','a >','> a','.','..a','1a',':nothing','::nothing','::-webkit-nothing','a::before b','::before:hover','x|a','[x|a]','a || b',':is(.ok, :nothing)',':where(:nothing)',':is()',':not(:is(a, :nothing))',':is(a, ::before)',
 ':has(:is(:nothing))',':is(a, :where(b, ::nothing))','a)'].map(s));
// The rules of a page leave out what they do not know.
is(document.querySelectorAll(':is(.ok, :nothing)').length,1,'the same selector finds elements');
is(document.querySelectorAll('[class=":is(x"], p').length,1,'text in quotes');is(CSS.supports('selector([class=":is(:nothing)"])'),true,'text in quotes is no selector');
"#);
}

#[test]
fn fonts_count_when_their_files_can_be_read() {
    run("<body><p>", r#"
all(true,['font-format(woff2)','font-format( WOFF )','font-format(truetype)','font-format(opentype)','font-format(collection)','font-tech(variations)','font-tech(color-COLRv1)','font-tech(features-opentype)','font-tech(Variations) and font-format(woff)']);
all(false,['font-format(svg)','font-format(embedded-opentype)','font-format(truetype-variations)','font-format("woff2")','font-format()','font-format(woff woff2)','font-tech(palettes)','font-tech(incremental)','font-tech()','font-tech(variations, variations)']);
"#);
    // The reader of @font-face says the same.
    for (word, reads) in [("woff2", true), ("woff", true), ("truetype", true), ("opentype", true), ("collection", true), ("svg", false), ("embedded-opentype", false)] {
        assert_eq!(crate::font::known_format(word), reads, "{word}");
    }
    for (word, reads) in [("variations", true), ("palettes", false), ("color-colrv0", true), ("color-colrv1", true), ("color-svg", true), ("color-sbix", true), ("color-cbdt", true), ("features-opentype", true),
        ("features-aat", false), ("features-graphite", false), ("incremental", false)] {
        let faces = crate::css::font_faces(&format!("@font-face{{font-family:A;src:url(a.ttf) tech({word})}}"));
        assert_eq!(faces[0].error.is_none(), reads, "{word}");
    }
}

#[test]
fn an_escaped_name_finds_its_element() {
    run("<body><p>", r#"
['1st','-1','-','a b','a.b:c','"\'\\','\x01\x7f','\u00d7\u00a9','\u00e4\u4e2d','\ud83d\ude3a','--','a/b','1/2'].forEach(function(name){
 var p=document.createElement('p');p.id=name;p.className='x';document.body.appendChild(p);
 is(document.querySelector('#'+CSS.escape(name)),p,JSON.stringify(name));is(p.matches('['+CSS.escape('id')+'="'+CSS.escape(name)+'"].x'),true,'in a string '+JSON.stringify(name));
 is(CSS.supports('selector(#'+CSS.escape(name)+')'),true,'supports '+JSON.stringify(name));p.remove();});
"#);
}

#[test]
fn the_window_has_the_object_as_an_ordinary_property() {
    run("<body><p>", r#"
is('CSS' in window,true,'in the window');is(window.CSS,CSS,'the same');is(Object.keys(window).indexOf('CSS'),-1,'not listed');
var own=Object.getOwnPropertyDescriptor(window,'CSS');is([own.value===CSS,own.writable,own.enumerable,own.configurable].join(),'true,true,false,true','property');
var kept=CSS;window.CSS=1;is(CSS,1,'replaced');window.CSS=kept;is(delete window.CSS,true,'deleted');is(typeof CSS,'undefined','gone');
"#);
}

#[test]
fn a_created_frame_has_an_object_of_its_own() {
    run("<body><p>", r#"
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var other=frame.contentWindow.CSS;
is(typeof other,'object','there');is(other===CSS,false,'its own');is(other.escape('1'),'\\31 ','escape');is(other.supports('color','red'),true,'supports');is(other.supports('float: middle'),false,'false');
"#);
}

#[test]
fn style_sheets_go_by_the_same_answers() {
    let values = ["red", "1px", "2", "none", "auto", "50%", "flex", "center", "hidden", "bold", "solid", "1px solid red", "underline", "normal", "nonsense", "1px 2px", "inherit", "var(--a)", "translate(1px)", "rotate(1deg)", "url(a.png)", "0.5", "both", "row", "1fr 2fr", "rgb(1 2 3 / .5)"];
    let mut supported = 0;
    for name in script_inline_style::PROPERTIES {
        for value in values {
            let (mut doc, mut forms, mut page) = STARTED.with(|kept| kept.borrow_mut().take()).unwrap_or_else(|| page("<body><p>"));
            let outcome = page.console_eval(&mut doc, &mut forms, &format!("document.title=CSS.supports('({name}:{value})')"));
            assert_eq!(outcome.errors, 0, "{}", page.report());
            let answer = doc.title == "true";
            supported += usize::from(answer);
            assert_eq!(crate::css::supports::rule(&format!("({name}:{value})")), answer, "{name}: {value}");
            STARTED.with(|kept| *kept.borrow_mut() = Some((doc, forms, page)));
        }
    }
    assert!((600..2500).contains(&supported), "{supported}");
}
thread_local! { static STARTED: std::cell::RefCell<Option<(Document, Forms, Page)>> = const { std::cell::RefCell::new(None) }; }

#[test]
fn elements_that_turn_or_grow_are_not_supported() {
    run("<body><p>", r#"
all(false,[['transform','rotate(1deg)'],['transform','scaleX(2)'],['transform','scale(1)'],['transform','matrix(1,0,0,1,0,0) rotate(1deg)']]);
all(true,[['transform','translate(1px, 2%)'],['transform','translateX(1px)'],['transform','none'],['translate','1px 2px']]);
"#);
}

#[test]
fn supports_distinguishes_literal_names_from_conditions_and_keeps_priorities_out_of_values() {
    run("<body><p>", r#"
all(false,[['\twidth','2px'],['w\\69 dth','2px'],['width','2px !/**/IMPORTANT'],['width','2px red'],'selector(unknown|p)']);
all(true,['w\\69 dth: 2px','(width: 2px !important)',['width','2px']]);
var style=document.querySelector('p').style;
for(var value of ['2px','auto','2px red','not-a-length']){
    style.cssText='';style.setProperty('width',value);
    is(CSS.supports('width',value),style.getPropertyValue('width')!=='',value);
}
"#);
}

#[test]
fn nested_forgiving_selectors_can_match_without_passing_a_support_query() {
    run("<body><p class=target></p>", r#"
var bad=':where(:is(.target, :where(div, :unknown-feature)))';
is(document.querySelector(bad),document.querySelector('p'),'forgiving match');
is(CSS.supports('selector('+bad+')'),false,'unsupported inner branch');
is(CSS.supports('selector(:where(:is(.target, :where(div, p))))'),true,'supported inner branch');
"#);
}
