use super::*;

fn sprite(body: &str) -> Sprite {
    Sprite::parse(format!("<svg xmlns='http://www.w3.org/2000/svg'>{body}</svg>").as_bytes(), &|| Ok(())).unwrap()
}

#[test]
fn svg_sprite_pieces_hold_only_what_the_element_needs() {
    let many: String = (0..5000).map(|at| format!("<symbol id='i{at}'><path d='M0 0h{at}'/></symbol>")).collect();
    let file = sprite(&format!("<linearGradient id='g'/><g fill='red'><rect id='a' style='fill: url(\"#g\")' onclick='x()' data-a='1'/><rect id='b'/></g>{many}"));
    let piece = file.piece(&[file.find("a").unwrap()], 3).unwrap();
    let mark = format!("{MARK}3{MARK}");
    assert_eq!(piece.text, format!("<svg id=\"{mark}{MARK}\"><linearGradient id=\"{mark}g\"></linearGradient><g fill=\"red\">\
        <rect id=\"{mark}a\" style=\"fill:url(&quot;#{mark}g&quot;);\"></rect></g></svg>"));
    assert_eq!(piece.events.len(), 4);
    assert!(file.find("i4999").is_some() && file.find("x").is_none());
}

#[test]
fn svg_sprite_pieces_name_their_variables_and_window_units() {
    let file = sprite("<style>#a{fill:var( --one, var(--two))}</style><rect id='a' width='5vw'/><rect id='b' stroke='var(--three)'/>");
    let piece = file.piece(&[file.find("a").unwrap()], 0).unwrap();
    assert_eq!((piece.variables.iter().map(String::as_str).collect::<Vec<_>>(), piece.window), (vec!["--one", "--two"], true));
    let piece = file.piece(&[file.find("b").unwrap()], 0).unwrap();
    assert_eq!((piece.variables.iter().map(String::as_str).collect::<Vec<_>>(), piece.window), (vec!["--three"], false));
}

#[test]
fn svg_sprite_pieces_keep_text_but_no_scripts_or_links_to_files() {
    let file = sprite("<g id='a'> <title>T</title><script>x</script><text>A &amp; B<tspan>C</tspan></text><image href='b.png'/><use href='c.svg#d'/><use href='#a'/></g>");
    let text = file.piece(&[file.find("a").unwrap()], 0).unwrap().text;
    for part in ["A &amp; B<tspan", ">C</tspan>"] { assert!(text.contains(part), "{part}: {text}"); }
    for part in ["script", "title", "b.png", "c.svg"] { assert!(!text.contains(part), "{part}: {text}"); }
    assert_eq!(text.matches("href=\"\"").count(), 2);
}
