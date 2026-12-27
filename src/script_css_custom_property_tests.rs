//! Custom properties that scripts set, read and remove in the style of an element.
use super::*;

fn page(body: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(&format!("<!doctype html><body>{body}</body>"));
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    page.set_geometry(crate::script_geometry::Geometry::new(600, 400, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::system()));
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    (doc, forms, page)
}

const START: &str = "var t=document.getElementById('t'),s=t.style,c=getComputedStyle(t);\
    function same(a,b,what){if(a!==b)throw what+': '+JSON.stringify(a)+' is not '+JSON.stringify(b)}";

fn check(body: &str, source: &str) {
    let (mut doc, mut forms, mut page) = page(body);
    run(&mut doc, &mut forms, &mut page, &format!("{START}{source}"));
}

#[test]
fn a_custom_property_takes_every_value_that_a_style_sheet_could_have() {
    check("<p id=t>", r##"
        [ "url(a.png)", "url( 'a b.png' )", "url(data:image/svg+xml;utf8,<svg>!</svg>)", "'it is; } !'", '"a\\"b"', "{a:b;c:{d}}", "[1,(2)]", "\\31 0px", "@media", "#fff", "a/b",
          "url(a.png) , url(b.png)", "/* note */ x" ].forEach(function(value){
            s.setProperty('--x', value);
            same(s.getPropertyValue('--x'), value, 'value');
            same(s.length, 1, 'count');
            s.setProperty('--x', '  ' + value + '\n', 'important');
            same(s.getPropertyValue('--x'), value, 'white space');
            same(s.getPropertyPriority('--x'), 'important', 'priority');
            same(s.removeProperty('--x'), value, 'removed');
            same(s.length, 0, 'rest');
            s.cssText = 'color: red; --x: ' + value + '; width: 1px';
            same(s.getPropertyValue('--x'), value, 'block');
            same(s.width, '1px', 'behind the block');
            s.cssText = '';
        });
        // These are no values, and what was there stays.
        s.setProperty('--x', 'kept');
        ['a;b', 'a}', ')', 'a!b', 'a !important', "'a\nb'", 'url(a b)', '(]'].forEach(function(value){
            s.setProperty('--x', value);
            same(s.getPropertyValue('--x'), 'kept', value);
        });
        s.setProperty('--x', 'other', 'wrong');
        same(s.getPropertyValue('--x'), 'kept', 'wrong priority');
    "##);
}

#[test]
fn an_empty_text_removes_a_custom_property_and_white_space_empties_it() {
    check("<p id=t>", r##"
        s.setProperty('--x', ' ');
        same(s.length + s.getPropertyValue('--x'), '1', 'empty value');
        same(c.getPropertyValue('--x'), '', 'computed');
        s.width = 'var(--x) 7px';
        s.setProperty('--x', '');
        same(s.getPropertyValue('--x') + s.length, '1', 'removed');
        s.setProperty('--x', 'a\0b\r\nc');
        same(s.getPropertyValue('--x'), 'a\ufffdb\nc', 'text as the standard prepares it');
        // The end of the text closes what is open.
        s.setProperty('--x', '(a "b');
        same(s.getPropertyValue('--x'), '(a "b")', 'closed');
    "##);
}

#[test]
fn a_custom_property_can_have_every_name() {
    check("<p id=t style='--a\\:b: 1; --\\31 : 2; c\\olor: red'>", r##"
        same(s.getPropertyValue('--a:b') + s.getPropertyValue('--1') + s.color, '12red', 'markup');
        same(s.item(0) + ' ' + s.item(1), '--a:b --1', 'names');
        same(s.getPropertyValue('--a\\:b'), '', 'the name is no style sheet');
        ['--a:b', '--1', '--a b', '--a;b', '--a}', '--\\', '--"', '--\u00e9', '--a\nb', '---'].forEach(function(name){
            s.setProperty(name, 'first');
            s.setProperty(name, 'url(x)');
            same(s.getPropertyValue(name), 'url(x)', name);
            same(c.getPropertyValue(name), 'url(x)', 'computed ' + name);
            same(s.item(s.length - 1) === name || name === '--a:b' || name === '--1', true, 'item ' + name);
            var text = s.cssText;
            s.cssText = text;
            same(s.cssText, text, 'text of ' + name);
            same(s.getPropertyValue(name), 'url(x)', 'again ' + name);
            same(s.removeProperty(name), 'url(x)', 'removed ' + name);
            same(s.getPropertyValue(name), '', 'gone ' + name);
        });
        s.color = 'blue';
        same(s.cssText, 'color: blue;', 'rest');
        s.setProperty('--', 'x');
        same(s.length, 1, 'no name');
        s.setProperty('--n\0', 'null');
        same(s.item(1) + s.getPropertyValue('--n\0'), '--n\ufffdnull', 'null character');
    "##);
}

#[test]
fn a_declaration_behind_an_open_value_stands_alone() {
    for (style, name, value) in [("--x: (a", "--x", "(a)"), ("--x: 'a", "--x", "'a'"), ("--x: [{b", "--x", "[{b}]"), ("--x: url(a", "--x", "url(a)"), ("color: rgb(1, 2, 3", "color", "rgb(1, 2, 3)"), ("--x: a /* b", "--x", "a /* b*/")] {
        check(&format!("<p id=t style=\"{style}\">"), &format!("same(s.getPropertyValue('{name}'),\"{value}\",'open');s.width='9px';\
            same(s.width+s.length,'9px2','set');same(s.getPropertyValue('{name}'),\"{value}\",'still');same(t.offsetWidth,9,'used');"));
    }
}

#[test]
fn strings_addresses_and_escapes_of_other_properties_are_read_as_in_style_sheets() {
    check("<p id=t>", r##"
        // The text that is set, and what the style has then.
        [ ['width', '1\\70 x', '1px'], ['color', '\\72 ed', 'red'], ['color', 'rgb(0, 0, 255', 'rgb(0, 0, 255)'], ['width', 'calc((1px + 2px) * 2', 'calc((1px + 2px) * 2)'],
          ['background', 'url(a\\)b.png) r\\65 d', 'url(a\\)b.png) red'], ['background', 'url("a b.png', 'url("a b.png")'], ['background-image', 'url(a\\ b.png)', 'url(a\\ b.png)'],
          ['background-image', "url('a\\'b.png", "url('a\\'b.png')"], ['background-image', 'url("a\\\nb.png")', 'url("a\\\nb.png")'], ['font-family', '"A;B', '"A;B"'], ['display', 'bl\\6f\tck', 'block']
        ].forEach(function(use){
            s.cssText = '';
            s.setProperty(use[0], use[1]);
            same(s.getPropertyValue(use[0]), use[2], use.join());
            s.cssText = use[0] + ':' + use[1];
            same(s.getPropertyValue(use[0]), use[2], 'block ' + use.join());
        });
        // A broken string or address costs its own declaration only.
        s.cssText = 'color: red';
        [['background', 'url(a b)'], ['background', 'url("a\nb")'], ['background-image', 'url(a"b)'], ['width', '\\31 px'], ['color', 'r\\ ed'], ['font-family', '"a\nb"']].forEach(function(use){
            s.setProperty(use[0], use[1]);
            same(s.cssText, 'color: red;', use.join());
        });
        s.cssText = 'width: "a\nb; height: 1px; color: blue; background: url(a"b); height: 3px';
        same(s.cssText, 'color: blue; height: 3px;', 'behind broken text');
    "##);
}

#[test]
fn styles_use_the_values_that_scripts_have_set() {
    check("<p id=t>", r##"
        s.setProperty('--w', '40px');
        s.setProperty('--a b', '{none}');
        s.width = 'calc(var(--w) * 2)';
        same(t.offsetWidth, 80, 'width');
        // Every property takes a use of one, with every other text in it.
        s.setProperty('--b c', 'red');
        [['width', 'var(--w, "a;b")'], ['color', 'var(--b\\ c)'], ['background', 'var(--none, url("a}.png"))'], ['background-image', 'var(--none, none)'], ['height', 'var(--none, {x})']].forEach(function(use){
            s.setProperty(use[0], use[1]);
            same(s.getPropertyValue(use[0]), use[1], use[0]);
        });
        same(c.getPropertyValue('color') + t.offsetWidth, 'rgb(255, 0, 0)40', 'used');
        s.width = 'var(w)';
        s.width = 'var(--w, 1px) ;';
        same(s.width, 'var(--w, "a;b")', 'incomplete uses');
        s.width = 'var(--w';
        same(s.width, 'var(--w)', 'closed at the end of the text');
        var changes = new MutationObserver(function(){});
        changes.observe(t, {attributes: true});
        s.setProperty('--w', '40px');
        s.setProperty('--w', ' 40px ');
        same(changes.takeRecords().length, 0, 'the same value again');
    "##);
}
