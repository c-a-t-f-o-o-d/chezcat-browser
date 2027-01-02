use super::*;
use crate::app::session::{Limits, Session};
use crate::app::App;
use crate::layout::ViewportLayout;

/// Shows a page in a window with the fonts of the system, and passes its
/// layout and the copy of the window.
fn with_page(markup: &str, look: impl Fn(&ViewportLayout, &ShownPage)) { with_fonts(crate::fonts::Book::system(), markup, look); }

fn with_fonts(fonts: crate::fonts::Book, markup: &str, look: impl Fn(&ViewportLayout, &ShownPage)) {
    let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    session.with_active(window, |app| {
        app.base_fonts = fonts;
        app.fonts = app.base_fonts.clone();
        app.resize(500, 420);
        app.scripts_enabled = true;
        let mut loaded = crate::loader::local_with_scripts(&crate::navigation::Location::home(), true).unwrap();
        loaded.document = crate::html::parse_loaded_document_with_scripting(markup, true, &|| Ok(())).unwrap();
        loaded.raw = markup.into();
        loaded.scripts.clear();
        loaded.initial_viewport = None;
        assert!(app.finish_navigation(crate::app::NavigationKind::New, loaded, false));
        app.test_wait_for_native_page();
        let frame = app.native_page_frame().unwrap();
        look(&frame.viewport, &frame.shown);
    }).unwrap();
}

/// Both answer every question in the same way.
fn compare(layout: &ViewportLayout, copy: &ShownPage) {
    let layout: &dyn ShownContent = layout;
    let numbers = |page: &dyn ShownContent| (page.height(), page.scroll_width(), page.has_fixed_paint(), page.root(), page.reached_limit(), page.text_count());
    assert_eq!(numbers(layout), numbers(copy));
    assert!(layout.parts().eq(copy.parts()) && layout.parts().rev().eq(copy.parts().rev()));
    assert!(layout.backgrounds().eq(copy.backgrounds()));
    assert_eq!(layout.hints(), copy.hints());
    for ((index, one), (_, two)) in texts(layout).zip(texts(copy)) {
        let place = |text: &dyn ShownText| (text.x(), text.y(), text.width(), text.height(), text.text().to_owned(), text.separator(), text.quarters());
        assert_eq!(place(one), place(two));
        assert_eq!(layout.text_clip(index), copy.text_clip(index));
        let count = one.text().chars().count();
        for start in 0..=count + 1 {
            for end in [start, start + 1, count] { assert_eq!(one.part(start, end), two.part(start, end), "{:?} from {start} to {end}", one.text()); }
        }
        for x in -20..one.width().max(one.height()) + 20 { assert_eq!(one.character_at(x), two.character_at(x), "{:?} at {x}", one.text()); }
    }
    for node in 0..400 { assert_eq!(layout.control(node), copy.control(node)); }
    for y in -2..layout.height() + 2 {
        for x in -2..500 { assert_eq!(layout.hit(x, y), copy.hit(x, y), "{x}, {y}"); }
    }
}

#[test]
fn the_window_finds_the_same_texts_and_characters_as_the_layout() {
    with_page("<!doctype html><style>body{margin:4px;font-size:18px}</style>
        <p>Office AVAVA \u{1f469}\u{200d}\u{1f680} e\u{301}e\u{301} \u{915}\u{94d}\u{937}\u{93f} wide</p>
        <p dir=rtl>\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{627}\u{644}\u{639}\u{631}\u{628}\u{64a}\u{629} 123 abc</p>
        <p style='letter-spacing:-14px'>Behind itself</p><p style='letter-spacing:9px;word-spacing:20px'>far apart</p>
        <pre>a\tb\nc\t\td</pre><p style='text-transform:uppercase'>stra\u{df}e</p><p style='white-space:nowrap;overflow:hidden;width:90px'>cut off at the side of the box</p>
        <p style='position:fixed;top:4px;right:4px'>fixed</p>
        <pre style='writing-mode:vertical-rl'>Down \u{5e9}\u{5dc}\u{5d5}\ta\nb</pre><p style='writing-mode:sideways-lr'>up</p><p style='writing-mode:vertical-rl;text-combine-upright:digits 2'>\u{4e2d}12\u{4e2d}</p>", |layout, copy| {
        assert!(copy.fixed);
        assert!([0, 1, 3].iter().all(|quarters| copy.texts.iter().any(|text| text.quarters == *quarters)));
        assert!(copy.texts.iter().any(|text| text.quarters == 1 && text.text == "\t"));
        // No place is between digits that share a room.
        let digits = copy.texts.iter().find(|text| text.quarters == 1 && text.text.contains("12")).unwrap();
        let (between, places) = (digits.text.chars().position(|character| character == '2').unwrap(), (0..digits.height).map(|x| digits.character_at(x)));
        assert!(places.clone().any(|place| place == between + 1) && !places.clone().any(|place| place == between));
        let kinds = copy.texts.iter().fold([false; 4], |[rtl, joined, behind, tab], text| match &text.edges {
            Edges::Shaped { rtl: right, starts, along } => [rtl || *right, joined || starts.is_some(),
                behind || along.windows(2).any(|pair| pair[1] < pair[0]), tab || text.text == "\t"],
            Edges::Even(_) => [rtl, joined, behind, tab],
        });
        assert_eq!(kinds, [true; 4], "a kind of text is missing");
        compare(layout, copy);
    });
}

#[test]
fn the_window_finds_the_same_characters_without_a_font() {
    with_fonts(crate::fonts::Book::empty(), "<!doctype html><body style='margin:4px;font-size:18px'><p>Aio e\u{301}e\u{301}x \u{1f1e9}\u{1f1ea} \u{5e9}\u{5dc}</p>", |layout, copy| {
        assert!(!copy.texts.is_empty() && copy.texts.iter().all(|text| matches!(text.edges, Edges::Even(_))));
        // No place is between a letter and its accent.
        let text = copy.texts.iter().find(|text| text.text.starts_with('e')).unwrap();
        let places: std::collections::BTreeSet<usize> = (0..text.width).map(|x| text.character_at(x)).collect();
        assert_eq!(places.into_iter().collect::<Vec<_>>(), [0, 2, 4, 5]);
        compare(layout, copy);
    });
}

#[test]
fn the_window_meets_the_same_elements_as_the_layout() {
    with_page("<!doctype html><style>body{margin:4px}#over{position:absolute;left:60px;top:30px;width:50px;height:40px;background:#fc0}
        #clip{overflow:hidden;width:80px;height:20px}#none{pointer-events:none}button{background-image:url(data:,x)}</style>
        <a href=one>A link <b>with parts</b></a> <span id=none>nothing here</span><div id=over>over</div>
        <div id=clip><a href=two>cut link that is longer than its box</a></div>
        <label>Name <input value=text></label><input type=checkbox><button>Press</button><textarea dir=rtl>area</textarea>
        <select><option>one<option>two</select><details><summary>More</summary>inside</details>
        <svg width=160 height=90><a href=three><circle cx=30 cy=30 r=22 /></a><rect x=60 y=4 width=20 height=40 transform='rotate(20)'/>
        <foreignObject x=80 y=20 width=70 height=60 transform='scale(1.1)'><a href=four>HTML in it</a><p>and text</p></foreignObject></svg>
        <p><math><mfrac><mi>a</mi><msqrt><mi>b</mi></msqrt></mfrac></math> <a href=five><math><mi>c</mi></math></a></p>
        <p style='position:fixed;right:0;top:0;width:40px'>fixed <a href=six>link</a></p>", |layout, copy| {
        let aims = &copy.aims;
        assert!(!aims.drawings.is_empty() && !aims.formulas.is_empty() && !aims.insets.is_empty());
        assert!(!copy.summaries.is_empty() && !copy.backgrounds.is_empty() && copy.controls.len() == 5);
        let links: std::collections::HashSet<&str> = (0..layout.height).flat_map(|y| (0..500).filter_map(move |x| copy.link_at(x, y))).collect();
        assert_eq!(links.len(), 6, "{links:?}");
        compare(layout, copy);
    });
}

#[test]
fn a_page_that_nests_too_deep_or_names_missing_places_is_refused() {
    use crate::wire::{across, Broken, Input, Pick, Wire};
    let nest = |levels: usize| {
        let mut aims = Aims::default();
        for node in 0..levels {
            let inset = Inset { node, aims, corner: (0, 0), area: ClipRect::new(0, 0, 1, 1), placed: Placed::any(&mut Pick::default()) };
            aims = Aims { insets: HashMap::from([(1, vec![inset])]), ..Aims::default() };
        }
        let mut bytes = crate::wire::Output::new();
        aims.write(&mut bytes);
        Aims::read(&mut Input::new(&bytes)).err()
    };
    // A layout nests eight times at most.
    assert_eq!((nest(8), nest(16), nest(17), nest(500)), (None, None, Some(Broken::Value), Some(Broken::Value)));

    let read = |edges: Edges| {
        let mut bytes = crate::wire::Output::new();
        edges.write(&mut bytes);
        Edges::read(&mut Input::new(&bytes)).err()
    };
    assert_eq!((read(Edges::Even(6)), read(Edges::Even(0))), (None, Some(Broken::Value)));
    for (along, starts, right) in [(vec![0, 5], None, true), (vec![0, 5], Some(vec![0, 1]), true), (vec![], None, false),
        (vec![0, 5], Some(vec![]), false), (vec![0, 5], Some(vec![0, 2]), false)] {
        assert_eq!(read(Edges::Shaped { along, starts, rtl: false }).is_none(), right);
    }
    assert_eq!(across(ShownPage { height: 7, ..ShownPage::default() }).height, 7);
}

#[test]
fn only_drawings_that_the_window_shows_send_their_targets() {
    with_page("<!doctype html><style>body{margin:0}svg{display:block}</style>
        <svg id=top width=100 height=100><circle cx=50 cy=50 r=40 /></svg><div style='height:900px'></div>
        <svg id=below width=100 height=100><circle cx=50 cy=50 r=40 /></svg>", |layout, copy| {
        assert_eq!((layout.drawings.len(), copy.aims.drawings.len()), (2, 1));
        // The corner belongs to the drawing and the middle to the circle.
        let nodes = |page: &dyn ShownContent, y| [(1, y + 1), (50, y + 50)].map(|(x, y)| page.element_node_at(x, y));
        let [corner, middle] = nodes(copy, 0);
        assert_ne!(corner, middle);
        assert_eq!(nodes(layout, 0), [corner, middle]);
        let [corner, middle] = nodes(layout, 1000);
        assert_ne!(corner, middle);
        assert_eq!(nodes(copy, 1000), [corner, corner]);
    });
}
