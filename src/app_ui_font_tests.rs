//! Browser font integration through native input, painting and staged settings.
//! The correctness witnesses use original font data, not installed fonts.
use super::*;
use crate::profile::UiFont;
use std::io::Write;
use std::sync::Arc;

fn fixture() -> App {
    let mut app = App::new();
    app.base_fonts.add_installed(
        crate::css::font_families::Generic::SystemUi,
        Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap()),
    );
    app.fonts = app.base_fonts.clone();
    app.document = html::parse(
        "<!doctype html><title>Browser font fixture</title><style>body{margin:12px;font:28px 'system-ui',system-ui}p{margin:0}</style><p>A. AV oé A.</p>",
    );
    app.forms = Forms::new(&app.document);
    app.resize(800, 520);
    app.reflow();
    app
}

fn pixel(canvas: &Canvas, x: i32, y: i32) -> u32 {
    canvas.pixels[y as usize * canvas.width + x as usize]
}

fn page_pixels(app: &App, canvas: &Canvas) -> Vec<u32> {
    canvas.pixels[app.content_top() as usize * canvas.width
        ..app.content_bottom() as usize * canvas.width].to_vec()
}

fn layout_signature(app: &App) -> Vec<(String, i32, i32, i32, i32)> {
    app.page.runs.iter().map(|run|
        (run.text.clone(), run.x, run.y, run.width(), run.height())).collect()
}

#[test]
fn browser_font_address_pointer_selection_caret_and_replacement_share_metrics() {
    let mut app = fixture();
    let location = app.location.display();
    app.focus = Focus::Address;
    app.address.set("AV o AV o");
    app.sync_ui_editors();
    let font = app.ui_font_spec(2).unwrap();
    let shape = font.shape(&app.address.text());
    assert_ne!(shape.x(2), 24, "fixture must exercise proportional positions");
    let (left, _) = app.address_rect();
    let start = left + 8 + shape.x(2);
    let end = left + 8 + shape.x(5);
    app.pointer_down(start, 27, false);
    assert_eq!(app.address.cursor, 2);
    app.pointer_move(end, 27, true);
    assert_eq!(app.address.range(), 2..5);
    assert_eq!(app.address.selected(), " o ");
    let canvas = app.draw();
    let palette = app.browser_palette();
    assert_eq!(pixel(&canvas, start, 13), palette.selected);
    assert_eq!(pixel(&canvas, end - 1, 13), palette.selected);
    assert_eq!(pixel(&canvas, end, 13), palette.foreground,
        "the caret ends the same selected glyph interval that was hit");
    app.pointer_up(end, 27);
    app.pointer_down(left + 8, 27, false);
    app.pointer_up(left + 8, 27);
    assert_eq!(app.address.cursor, 0);

    app.resize(480, 360);
    app.key(0x41, true, false, false);
    app.paste(&"AV o ".repeat(80));
    assert!(app.address.offset > 0);
    let visible: String = app.address.chars[app.address.offset..].iter().collect();
    let available = app.address_rect().1 - 16;
    assert!(font.shape(&visible).x(app.address.cursor - app.address.offset) <= available);
    app.key(0x41, true, false, false);
    let mut replacement = String::new();
    for ch in "AV o".chars() {
        app.text_input(ch);
        replacement.push(ch);
        app.resize(app.width, app.height);
        let canvas = app.draw();
        assert_eq!(app.address.text(), replacement);
        assert_eq!(app.address.offset, 0, "a short replacement starts at its first glyph");
        let (left, _) = app.address_rect();
        let caret = font.shape(&replacement).x(app.address.cursor);
        assert_eq!(pixel(&canvas, left + 8 + caret, 20), palette.foreground);
    }
    assert_eq!(app.location.display(), location, "editing does not navigate");
}

#[test]
fn browser_font_settings_change_chrome_but_leave_page_fonts_and_pixels_independent() {
    let mut app = fixture();
    app.address.set("A... AV o");
    let first = app.draw();
    let chrome_end = app.chrome_bottom() as usize * first.width;
    let chrome_before = first.pixels[..chrome_end].to_vec();
    let browser_width = app.ui_font_spec(2).unwrap().measure("A.");

    // Page-admitted faces live in the page book, even when they use the same
    // family name as the browser's local face. This face has different period
    // coverage/kerning, so a leaked page choice would alter browser metrics.
    app.fonts.add(
        "system-ui".into(), 400, false,
        Arc::new(crate::font::Font::parse(&crate::font::tests::positive_boundary_fixture()).unwrap()),
    ).unwrap();
    app.reflow();
    let page_font = crate::text::FontSpec::new(&app.fonts, &[crate::css::FontFamily::Named("system-ui".into())], 400, false, 16.0).unwrap();
    assert_ne!(page_font.measure("A."), browser_width);
    assert_eq!(app.ui_font_spec(2).unwrap().measure("A."), browser_width);
    let system = app.draw();
    assert_eq!(system.pixels[..chrome_end], chrome_before,
        "a page face with the same family name cannot restyle trusted chrome");
    let page = page_pixels(&app, &system);
    let layout = layout_signature(&app);
    let nodes = app.document.nodes.as_ptr();
    let epoch = app.script_epoch;

    app.input_settings_action("Open").unwrap();
    app.input_settings_action("Font:original").unwrap();
    app.input_settings_action("Apply").unwrap();
    assert_eq!(app.profile.data().settings.ui_font, UiFont::Original);
    assert!(app.ui_font_spec(2).is_none());
    let original = app.draw();
    assert_ne!(original.pixels[..chrome_end], system.pixels[..chrome_end]);
    assert_eq!(page_pixels(&app, &original), page);
    assert_eq!(layout_signature(&app), layout);
    assert_eq!(app.document.nodes.as_ptr(), nodes);
    assert_eq!(app.script_epoch, epoch);

    app.input_settings_action("Open").unwrap();
    app.input_settings_action("Font:system").unwrap();
    app.input_settings_action("Apply").unwrap();
    let restored = app.draw();
    assert_eq!(page_pixels(&app, &restored), page);
    assert_eq!(layout_signature(&app), layout);
    assert_eq!(app.ui_font_spec(2).unwrap().measure("A."), browser_width);
    installed_font_shots();
}

fn installed_font_shots() {
    let Some(folder) = std::env::var_os("CHEZCAT_CHROME_SHOTS") else { return; };
    let book = crate::fonts::Book::system();
    if book.len() == 0 { return; }
    let folder = PathBuf::from(folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = App::new();
    app.base_fonts = book.clone();
    app.fonts = book;
    app.document = html::parse("<!doctype html><title>ChezCat typography</title><style>body{margin:32px;font:18px system-ui;color:#203847}h1{font-size:30px}</style><h1>ChezCat typography</h1><p>Browser controls use your chosen font.</p><p>This original offline page keeps its own typography.</p>");
    app.forms = Forms::new(&app.document);
    app.resize(1100, 740);
    app.reflow();
    for choice in UiFont::ALL {
        app.input_settings_action("Open").unwrap();
        app.input_settings_action(&format!("Font:{}", choice.key())).unwrap();
        app.input_settings_action("Apply").unwrap();
        app.menu = true;
        let canvas = app.draw();
        let path = folder.join(format!("ui-font-{}-installed-chrome.ppm", choice.key()));
        let mut output = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
        write!(output, "P6\n{} {}\n255\n", canvas.width, canvas.height).unwrap();
        for pixel in canvas.pixels {
            output.write_all(&[(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8]).unwrap();
        }
    }
}
