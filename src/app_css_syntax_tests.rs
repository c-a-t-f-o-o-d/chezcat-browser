//! Mistakes in the style sheets of a page, in a window that keeps its page and
//! in one whose page has a thread of its own.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Each box is 40 pixels wide if the rules behind a mistake still count.
const SHEET: &str = "<!-- #a{width:40px} -->\r\n\
    .none{background:url(it's/*.png)}\r\n#b{width:40px}\r\
    #c{width:9px;content:\"open\r\n;width:40px;height:url(a{b)}\n\
    @media screen{#d{width:40px} mistake; #e{width:9px;.x{width:1px} w\\69 dth:40p\\78}\0{}}\n\
    #f{width:40px} } #f{width:9px}\n@import url(it's;a.css);#g{width:[);width:9px];width:40px";

fn check(app: &mut App, expected: &str) {
    let limit = Instant::now() + Duration::from_secs(20);
    while !app.document.title.starts_with("widths") {
        assert!(Instant::now() < limit, "{} {}", app.document.title, app.status);
        app.poll_load();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(app.document.title, expected);
}

/// Opens a page in a window that keeps it and in one with a thread for it.
fn open_in_both(page: &std::path::Path, expected: &str) {
    let run = |app: &mut App| {
        app.scripts_enabled = true;
        app.resize(640, 480);
        app.open(page);
        check(app, expected);
    };
    run(&mut App::new());
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, run).unwrap();
}

#[test]
fn a_page_keeps_the_rules_behind_a_mistake() {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!("chezcat-css-syntax-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("a.css"), SHEET).unwrap();
    let boxes: String = ('a'..='g').map(|id| format!("<div id={id}>x</div>")).collect();
    for (name, sheet) in [("link", "<link rel=stylesheet href=a.css>".to_owned()), ("style", format!("<style>{SHEET}</style>"))] {
        let page = folder.join(format!("{name}.html"));
        std::fs::write(&page, format!("<!doctype html><html><head><title>-</title>{sheet}</head><body>{boxes}<div id=h style=\"width:40px;x{{width:9px}}@y;height:url(it's);}} width:9px\">x</div><div id=i>x</div><script>
            document.getElementById('i').style.cssText='width:40px;height:url(a b;width:9px);--x:{{a;b}}';
            var out='widths';for(var id of 'abcdefghi')out+=' '+id+document.getElementById(id).offsetWidth;document.title=out;</script></body></html>")).unwrap();
        open_in_both(&page, "widths a40 b40 c40 d40 e40 f40 g40 h40 i40");
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

/// Names with escapes, long names, pictures as addresses, and a value that grows
/// without end, in sheets, attributes and scripts.
#[test]
fn custom_properties_take_long_and_escaped_values() {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!("chezcat-css-values-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir(&folder).unwrap();
    let long = "--component__element--hover--".to_owned() + &"part-".repeat(30);
    let grows: String = (1..40).map(|n| format!("--g{n}:var(--g{0}) var(--g{0});", n - 1)).collect();
    let boxes: String = ('a'..='f').map(|id| format!("<div id={id}>x</div>")).collect();
    let page = folder.join("page.html");
    std::fs::write(&page, format!("<!doctype html><html><head><title>-</title><style>
        :root{{{long}:40px;--w\\.5:40px;--g0:x;{grows}}}
        #a{{width:var({long})}}#b{{width:v\\61r(--w\\2e 5)}}#c{{width:var(--g39,40px)}}#d{{--dots\\:x:40px;width:var(--dots\\:x,9px)}}#e{{--half:4;width:var(--half)0px}}</style></head>
        <body>{boxes}<div id=g style=\"background:url(data:image/png;base64,{0});width:40px\">x</div><script>
        var by=id=>document.getElementById(id),long='A'.repeat(100000);
        by('f').style.setProperty('--long',long);by('f').style.setProperty('--a;width','9px');by('f').style.width='40px';
        var out='widths';for(var id of 'abcdfg')out+=' '+id+by(id).offsetWidth;
        out+=' e'+(by('e').offsetWidth>40)+' '+getComputedStyle(by('f')).getPropertyValue('--long').length+' '+getComputedStyle(by('d')).getPropertyValue('--dots:x')+' '+getComputedStyle(by('a')).getPropertyValue('{long}');
        document.title=out;</script></body></html>", "A".repeat(100_000))).unwrap();
    open_in_both(&page, "widths a40 b40 c40 d40 f40 g40 etrue 100000 40px 40px");
    std::fs::remove_dir_all(&folder).unwrap();
}

/// The same declaration has the same result in a file, a `style` element, an
/// attribute, `cssText`, `setProperty()` and the member of the property.
#[test]
fn every_entry_reads_a_declaration_alike() {
    // Behind a width of 40 pixels.
    const VALUES: &[(&str, u32)] = &[
        ("16px", 16), ("16PX", 16), ("+16px", 16), ("1.6e1px", 16), ("160E-1px", 16), ("/**/16px/**/", 16), ("calc(8px + 8px)", 16), ("calc(8px /**/+/**/ 8px)", 16), ("calc(/**/8px*/**/2)", 16), ("0", 0), ("-0px", 0),
        ("9.px", 40), ("9.e0px", 40), ("9", 40), ("-9px", 40), ("9 px", 40), ("9/**/px", 40), ("infpx", 40), ("nanpx", 40), ("+ 9px", 40), ("9px 9px", 40), ("9px)", 40), ("9pxx", 40), ("'9px'", 40), ("calc(4px+4px)", 40), ("calc(4px/**/+/**/4px)", 40),
        ("calc(4px +/**/4px)", 40), ("calc(4px + 4)", 40), ("calc(9)", 40), ("calc()", 40), ("url(9px)", 40), ("[9px]", 40), ("9px,", 40),
    ];
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!("chezcat-css-entries-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir(&folder).unwrap();
    let rules = |name: &str| VALUES.iter().enumerate().map(|(index, (value, _))| format!("#{name}{index}{{width:40px;width:{value}}}\n")).collect::<String>();
    std::fs::write(folder.join("a.css"), rules("a")).unwrap();
    let boxes: String = VALUES.iter().enumerate().map(|(index, (value, _))| format!("<p id=a{index}><p id=b{index}><p id=c{index} style=\"width:40px;width:{value}\"><p id=d{index}><p id=e{index}><p id=f{index}>")).collect();
    let values = VALUES.iter().map(|(value, _)| format!("{value:?}")).collect::<Vec<_>>().join(",");
    let expected = VALUES.iter().map(|(_, width)| width.to_string()).collect::<Vec<_>>().join(",");
    let page = folder.join("page.html");
    std::fs::write(&page, format!("<!doctype html><html><head><title>-</title><link rel=stylesheet href=a.css><style>{}</style></head><body>{boxes}<script>
        var values=[{values}],by=id=>document.getElementById(id),expected=[{expected}],out='widths';
        values.forEach(function(value,i){{by('d'+i).style.cssText='width:40px;width:'+value;var e=by('e'+i).style;e.width='40px';e.setProperty('width',value);var f=by('f'+i).style;f.width='40px';f.width=value;}});
        for(var name of 'abcdef')values.forEach(function(value,i){{var width=by(name+i).offsetWidth;if(width!==expected[i])out+=' '+name+' '+value+' '+width;}});
        document.title=out;</script></body></html>", rules("b"))).unwrap();
    open_in_both(&page, "widths");
    std::fs::remove_dir_all(&folder).unwrap();
}

/// A value that is not valid as a whole leaves the one before it, in a linked
/// file, a style element and an attribute, and also when a script writes them.
#[test]
fn a_value_with_a_mistake_leaves_the_earlier_one_on_a_page() {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!("chezcat-css-mistakes-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir(&folder).unwrap();
    // The property to read, or the width of the box, its value, and the declarations.
    const VALUES: &[(&str, &str, &str)] = &[("font-size", "31px", "font:31px a;font:32px inherit"), ("font-size", "31px", "font:31px a;font:32px b 1"), ("font-size", "32px", "font:31px a;font:32px b c1"),
        ("font-size", "31px", "font:31px a;font:normal normal normal normal normal 32px b"), ("", "50", "flex:0 0 50px;flex:0 0 inherit"), ("", "50", "flex:0 0 50px;flex:0 0 70px 0"),
        ("", "70", "flex:0 0 50px;flex:70px 0 0"), ("text-indent", "7px", "text-indent:7px;text-indent:8px 9px"), ("overflow-x", "hidden", "overflow:hidden;overflow:auto auto auto")];
    let rules = |name: &str| VALUES.iter().enumerate().map(|(index, value)| format!("#{name}{index}{{{}}}\n", value.2)).collect::<String>();
    std::fs::write(folder.join("a.css"), rules("a")).unwrap();
    let boxes: String = VALUES.iter().enumerate().map(|(index, value)| format!("<section><p id=a{index}></p><p id=b{index}></p><p id=c{index} style=\"{0}\"></p><p id=d{index}></p><p id=e{index}></p></section>", value.2)).collect();
    let values = VALUES.iter().map(|value| format!("{:?}", [value.0, value.1, value.2])).collect::<Vec<_>>().join(",");
    let page = folder.join("page.html");
    std::fs::write(&page, format!("<!doctype html><html><head><title>-</title><link rel=stylesheet href=a.css><style>section{{display:flex}}{}</style></head><body>{boxes}<script>
        var values=[{values}],out='widths of values',by=id=>document.getElementById(id),sheet=document.createElement('style');
        sheet.textContent=values.map((v,i)=>'#e'+i+'{{'+v[2]+'}}').join(' ');document.head.appendChild(sheet);
        values.forEach((v,i)=>{{by('d'+i).setAttribute('style',v[2]);for(var name of 'abcde'){{var box=by(name+i),is=v[0]?getComputedStyle(box).getPropertyValue(v[0]):''+box.offsetWidth;if(is!==v[1])out+=' '+name+' '+v[2]+' '+is;}}}});
        document.title=out;</script></body></html>", rules("b"))).unwrap();
    open_in_both(&page, "widths of values");
    std::fs::remove_dir_all(&folder).unwrap();
}

/// Class names of style systems with utility classes, in a style sheet and in
/// the queries of scripts, also for elements that change their class.
#[test]
fn class_names_with_signs_have_their_rules() {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!("chezcat-css-names-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir(&folder).unwrap();
    const RULES: &[(&str, &str)] = &[(r".md\:w-9", "md:w-9"), (r".w-1\/2", "w-1/2"), (r".p-0\.5", "p-0.5"), (r".w-\[16px\]", "w-[16px]"), (r".\32 xl", "2xl"), (r".\!m-0", "!m-0"), (r".a\,b", "a,b"), (r".\@lg", "@lg"), (r".\e9 t", "\u{e9}t")];
    let sheet: String = RULES.iter().enumerate().map(|(index, (selector, _))| format!("{selector}{{width:{}px}}\n", index + 21)).collect();
    std::fs::write(folder.join("a.css"), format!("@media (min-width:1px){{{sheet}}}")).unwrap();
    let boxes: String = RULES.iter().map(|(_, class)| format!("<p class=\"x {class}\">")).collect();
    let selectors = RULES.iter().map(|(selector, _)| format!("{selector:?}")).collect::<Vec<_>>().join(",");
    let page = folder.join("page.html");
    std::fs::write(&page, format!("<!doctype html><html><head><meta charset=utf-8><title>-</title><link rel=stylesheet href=a.css></head><body>{boxes}<p id=last><script>
        var out='widths of names',all=document.querySelectorAll('.x'),last=document.getElementById('last');
        [{selectors}].forEach(function(selector,i){{
            var box=all[i];
            if(box.offsetWidth!==i+21)out+=' width '+selector+' '+box.offsetWidth;
            if(document.querySelector(selector)!==box||!box.matches(selector)||box.closest(selector)!==box||document.querySelectorAll(selector).length!==1)out+=' query '+selector;
            last.className=box.className;if(last.offsetWidth!==i+21)out+=' change '+selector;last.className='';
        }});
        for(var bad of ['.1a','.a\u{d7}b','#1','.a:b/2'])try{{document.querySelector(bad);out+=' no error '+bad;}}catch(e){{if(e.name!=='SyntaxError')out+=' '+e.name;}}
        document.title=out;</script></body></html>")).unwrap();
    open_in_both(&page, "widths of names");
    std::fs::remove_dir_all(&folder).unwrap();
}
