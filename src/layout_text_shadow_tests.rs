use super::*;

fn zoomed(style: &str, body: &str, zoom: f32) -> Layout {
    let doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0;font:16px/20px serif;color:#102030}}p{{margin:0}}{style}</style><body>{body}"));
    build_viewport(&doc, 400, 400, zoom, &HashMap::new(), &HashMap::new())
}
fn page(style: &str, body: &str) -> Layout { zoomed(style, body, 1.0) }
fn casts(page: &Layout) -> Vec<(String, usize)> { page.runs.iter().filter(|run| !run.text.trim().is_empty()).map(|run| (run.text.trim().to_owned(), run.shadows.as_ref().map_or(0, |own| own.len()))).collect() }

#[test]
fn shadows_follow_the_style_and_the_zoom() {
    for zoom in [1.0, 2.0] {
        let found = zoomed("", "<p style='text-shadow:1px -2px 3px 4px red,inset .5em 0'>ab", zoom);
        let pixels = |length: f32| (length * zoom).round() as i32;
        assert_eq!(found.runs[0].shadows.as_deref().unwrap(), [
            Cast { offset: [pixels(1.0), pixels(-2.0)], deviation: 1.5 * zoom, spread: 4.0 * zoom, color: 0xffff_0000, linked: false, inset: false },
            Cast { offset: [pixels(8.0), 0], deviation: 0.0, spread: 0.0, color: 0xff10_2030, linked: true, inset: true },
        ]);
    }
    for none in ["none", "1px 1px transparent", "1px 1px rgb(0 0 0 / 0%)"] { assert!(page("", &format!("<p style='text-shadow:{none}'>a")).runs[0].shadows.is_none(), "{none}"); }
}

#[test]
fn shadows_change_no_place_and_no_height() {
    let body = "<p>one <b>two</b> three four <ruby>five<rt>six</rt></ruby><img width=9 height=9> seven<p>eight<div style='overflow:auto;width:50px;height:30px'>nine ten eleven</div>";
    let places = |page: &Layout| (page.height, page.runs.iter().map(|run| (run.text.clone(), run.x, run.y, run.width())).collect::<Vec<_>>(), format!("{:?}", page.items));
    let plain = page("body{width:120px}", body);
    let cast = page("body{width:120px;text-shadow:300px 900px 40px 20px red,-50px -50px}", body);
    assert_eq!(places(&plain), places(&cast));
    assert!(cast.runs.iter().filter(|run| !run.text.trim().is_empty()).all(|run| run.shadows.as_ref().is_some_and(|own| own.len() == 2)));
    assert!(plain.runs.iter().all(|run| run.shadows.is_none()));
}

#[test]
fn first_lines_and_first_letters_have_shadows_of_their_own() {
    let found = page("p{width:60px}p::first-line{text-shadow:1px 1px,2px 2px}", "<p>abcd efgh");
    assert_eq!(casts(&found), [("abcd".to_owned(), 2), ("efgh".to_owned(), 0)]);
    let found = page("p{text-shadow:1px 1px}p::first-letter{text-shadow:1px 1px,2px 2px}", "<p>abcd");
    assert_eq!(casts(&found), [("a".to_owned(), 2), ("bcd".to_owned(), 1)]);
}

#[test]
fn texts_with_the_same_shadows_share_them() {
    let found = page("body{text-shadow:1px 1px 2px}", "<p>a<b>b</b><p>c<i style=color:red>d</i><p style='text-shadow:1px 1px 2px'>e");
    let own: Vec<&Casts> = found.runs.iter().map(|run| run.shadows.as_ref().unwrap()).collect();
    assert!(Arc::ptr_eq(own[0], own[1]) && Arc::ptr_eq(own[0], own[2]));
    assert!(!Arc::ptr_eq(own[0], own[3]) && own[3][0].color == 0xffff_0000);
}

#[test]
fn the_reach_of_a_text_includes_its_shadows() {
    let found = page("", "<p style='text-shadow:10px 20px,-30px -40px 4px'>ab<p style='text-shadow:inset 90px 90px'>cd");
    let (first, second) = (&found.runs[0], &found.runs[1]);
    let (ink, all) = (first.ink_bounds(), first.opacity_paint_bounds());
    // A blur of 4 pixels can be seen for 8.
    assert_eq!([ink.left - all.left, ink.top - all.top, all.right - ink.right, all.bottom - ink.bottom], [38, 48, 10, 20]);
    let [above, below] = first.reach();
    assert!(-above <= all.top && first.height() + below >= all.bottom);
    assert_eq!(second.opacity_paint_bounds(), second.ink_bounds());
    // Text that runs down has its shadows at the same sides of the page.
    let down = page("", "<p style='writing-mode:vertical-rl;text-shadow:10px 20px,-30px -40px 4px'>ab");
    let (ink, all) = (down.runs[0].ink_bounds(), down.runs[0].opacity_paint_bounds());
    assert_eq!([ink.left - all.left, ink.top - all.top, all.right - ink.right, all.bottom - ink.bottom], [38, 48, 10, 20]);
}
