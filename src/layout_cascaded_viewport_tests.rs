use super::*;

#[test]
fn worker_formats_the_prepared_viewport_with_its_original_styles_and_hit_geometry() {
    let doc = crate::html::parse("<link id='sheet' rel='stylesheet' href='theme.css'><body><a id='target' href='next'>Target</a></body>");
    let find = |id| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
    let sheet = find("sheet");
    let target = find("target");
    let mut styles = HashMap::from([(sheet, String::from(
        "a{display:block;width:142px;color:#123456;--marker:retained;order:-7;z-index:5}a:nth-child(999){display:none}"
    ))]);

    fn observation(page: &ViewportLayout, node: usize) -> (u32, i32, Option<String>, Option<usize>) {
        let run = page.runs.iter().find(|run| run.text == "Target").unwrap();
        let x = run.x + run.width() / 2;
        let y = run.y + run.height() / 2;
        (run.color, page.border_rects[node].unwrap().width, page.link_at(x, y).map(str::to_owned), page.link_node_at(x, y))
    }

    let page = build_viewport_with_fonts_cached(&doc, 640, 480, 1.0, &styles, &HashMap::new(), None, &Book::empty(), None);
    let expected = observation(&page, target);
    assert_eq!(expected, (0x123456, 142, Some("next".into()), Some(target)));

    let result = std::thread::spawn(move || {
        let prepared = prepare_viewport_cascade(&doc, 640, 480, 1.0, &styles, None, None, None).unwrap();
        styles.insert(sheet, "a{display:none}".into());
        let page = build_cascaded_viewport(prepared, &HashMap::new(), &Book::empty()).unwrap();
        let (viewport, cache) = page.into_parts();
        assert!(cache.is_some());
        viewport
    }).join().unwrap();
    assert_eq!(observation(&result, target), expected);
    assert_eq!(result.computed_properties.read(target, "--marker"), Ok(Some("retained")));
    let style = result.computed_properties.read_presentation(target).unwrap().unwrap();
    assert_eq!(style.order.text(), "-7");
    assert_eq!(style.z_index.unwrap().text(), "5");
}
