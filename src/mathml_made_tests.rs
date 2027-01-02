//! mfenced stands for a row with signs. Both forms have to look the same.
use super::tests::{block, book, glyphs, picture, picture_with};
use super::*;

/// Compare a formula with mfenced with the one that it stands for.
fn same(attributes: &str, fenced: &str, written: &str) {
    let (a, b) = (picture_with(attributes, fenced, 1.0), picture_with(attributes, written, 1.0));
    assert_eq!(glyphs(&a), glyphs(&b), "{fenced}");
    assert!(a.marks == b.marks || a.marks.len() == b.marks.len() && a.marks.iter().zip(&b.marks).all(|(a, b)| (a.x, a.y, a.color, a.extent()) == (b.x, b.y, b.color, b.extent())), "{fenced}");
    assert_eq!((a.width, a.ascent, a.height), (b.width, b.ascent, b.height), "{fenced}");
}
const A: &str = "<mn>1</mn>";
const TALL: &str = "<mfrac><mn>1</mn><mfrac><mn>1</mn><mn>1</mn></mfrac></mfrac>";
fn sign(text: &str) -> String { format!("<mo>{text}</mo>") }
fn row(inner: &str) -> String { format!("<mrow>{inner}</mrow>") }

#[test]
fn mfenced_is_the_row_that_it_stands_for() {
    let (open, close, comma) = (sign("("), sign(")"), sign(","));
    same("", &format!("<mfenced>{A}{A}{A}</mfenced>"), &row(&format!("{open}{}{close}", row(&format!("{A}{comma}{A}{comma}{A}")))));
    same("", &format!("<mfenced>{A}</mfenced>"), &row(&format!("{open}{A}{close}")));
    same("", "<mfenced></mfenced>", &row(&format!("{open}{close}")));
    // Fences grow with their content, in every style and direction.
    for attributes in ["", "display=block", "dir=rtl", "mathsize=50%"] {
        same(attributes, &format!("<mfenced open='[' close='|'>{TALL}{A}</mfenced>"), &row(&format!("{}{}{}", sign("["), row(&format!("{TALL}{comma}{A}")), sign("|"))));
        same(attributes, &format!("<mfenced>{}{A}</mfenced>", sign("+")), &row(&format!("{open}{}{close}", row(&format!("{}{comma}{A}", sign("+"))))));
        same(attributes, &format!("{A}<mfenced>{A}</mfenced>{}<msup><mfenced>{TALL}</mfenced>{A}</msup>", sign("=")),
            &format!("{A}{}{}<msup>{}{A}</msup>", row(&format!("{open}{A}{close}")), sign("="), row(&format!("{open}{TALL}{close}"))));
    }
    let tall = |content: &str| glyphs(&block(content)).len() + picture(content).height as usize;
    assert!(tall(&format!("<mfenced>{TALL}</mfenced>")) > tall(&format!("<mfenced>{A}</mfenced>")));
    // One inside of the other.
    same("", &format!("<mfenced><mfenced open='['>{A}{A}</mfenced>{A}</mfenced>"),
        &row(&format!("{open}{}{close}", row(&format!("{}{comma}{A}", row(&format!("{}{}{close}", sign("["), row(&format!("{A}{comma}{A}")))))))));
}

#[test]
fn mfenced_has_the_signs_that_it_names() {
    let with = |signs: &[&str]| {
        let inner: String = (0..4).map(|index| format!("{A}{}", signs.get(index).map_or(String::new(), |text| sign(text)))).collect();
        row(&format!("{}{}{}", sign("("), row(&inner), sign(")")))
    };
    let four = |attributes: &str| format!("<mfenced {attributes}>{A}{A}{A}{A}</mfenced>");
    same("", &four(""), &with(&[",", ",", ","]));
    // The last one repeats, more are ignored, and white space does not count.
    same("", &four("separators=';,'"), &with(&[";", ",", ","]));
    same("", &four("separators=' ; \n , '"), &with(&[";", ",", ","]));
    same("", &four("separators=';|,+='"), &with(&[";", "|", ","]));
    same("", &four("separators=''"), &with(&[]));
    same("", &four("separators='  '"), &with(&[]));
    // An empty attribute leaves out its sign and its space.
    same("", &format!("<mfenced open='[' close=''>{TALL}</mfenced>"), &row(&format!("{}{TALL}", sign("["))));
    same("", &format!("<mfenced open='' close=''>{A}{A}</mfenced>"), &row(&row(&format!("{A}{}{A}", sign(",")))));
    same("", "<mfenced open='' close=''></mfenced>", "<mrow></mrow>");
    same("", &format!("<mfenced open=' | | ' close='||'>{A}</mfenced>"), &row(&format!("{}{A}{}", sign("| |"), sign("||"))));
}

#[test]
fn signs_of_mfenced_have_its_color_and_no_box() {
    let page = |markup: &str| {
        let doc = crate::html::parse(&format!("<!doctype html><style>math{{font:100px Test}}mfenced{{padding:7px;background:#00ff00;border:1px solid}}</style><math>{markup}</math>"));
        let styles: Vec<_> = crate::css::compute(&doc, &HashMap::new()).into_iter().map(std::sync::Arc::new).collect();
        let root = (0..doc.nodes.len()).find(|&node| is_root(&doc, node)).unwrap();
        (layout(&doc, &styles, &book(), 1.0, root, &HashMap::new()), doc.nodes.len())
    };
    let (it, count) = page(&format!("<mfenced mathcolor=red>{A}{A}</mfenced>"));
    // One background and four sides, and a box for each element alone.
    assert_eq!(it.marks.iter().filter(|mark| matches!(mark.ink, Ink::Rule { .. })).filter(|mark| mark.color == 0x00ff00).count(), 1);
    assert_eq!(it.parts.len(), 3);
    assert!(it.parts.iter().all(|part| part.node < count));
    assert!(it.marks.iter().filter(|mark| matches!(mark.ink, Ink::Glyph { .. })).all(|mark| mark.color == 0xff0000));
    // Only the text of the document can be found and copied.
    assert_eq!(it.words.iter().map(|word| word.text.as_str()).collect::<String>(), "11");
    // Hidden children count as little as they do in a row.
    same("", &format!("<mfenced>{A}<mn style='display:none'>1</mn>{A}</mfenced>"), &format!("<mfenced>{A}{A}</mfenced>"));
}

#[test]
fn an_empty_place_for_text_shows_a_square() {
    for content in ["", "<mi></mi>", "<mn> </mn>"] {
        same("", &format!("<maction actiontype=input>{content}</maction>"), "<mrow><mtext>\u{25a1}</mtext></mrow>");
    }
    same("", "<maction actiontype=input>ab</maction>", "<mrow><mtext>ab</mtext></mrow>");
    same("", &format!("<maction actiontype=input>{A}</maction>"), &row(A));
}
