//! The remembered facts equal a walk through the stack after every change.
use super::*;

fn walk(doc: &Document, open: &[usize]) -> (bool, bool) {
    let paragraph = open.iter().rev().map(|&node| (html_name(doc, node), scope_boundary(doc, node)))
        .find_map(|(name, boundary)| if name == "p" { Some(true) } else if boundary || name == "button" { Some(false) } else { None });
    (paragraph.unwrap_or(false), open.iter().any(|&node| html_name(doc, node) == "template"))
}

#[test]
fn facts_follow_every_change_of_the_stack() {
    // One element of each kind that the rules tell apart, in a flat list.
    let doc = parse_fragment("<p></p><button></button><div></div><template></template><object></object><svg><title></title><p></p></svg><table></table><math><mi></mi></math>",
        "div", true).unwrap();
    let count = doc.nodes.len();
    assert!(count > 9);
    let (mut open, mut plain) = (OpenElements::default(), Vec::new());
    let (mut seed, mut seen) = (7usize, [[false; 2]; 2]);
    for step in 0..20_000 {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff;
        let (choice, node) = (seed >> 8, 1 + (seed >> 12) % (count - 1));
        let at = if plain.is_empty() { 0 } else { (seed >> 5) % plain.len() };
        match choice % 9 {
            0..=3 => { open.push(node).unwrap(); plain.push(node); }
            4 => { assert_eq!(open.pop(), plain.pop()); }
            5 => { open.insert(at, node).unwrap(); plain.insert(at, node); }
            6 if !plain.is_empty() => { open.remove(at); plain.remove(at); }
            7 if !plain.is_empty() => { open.replace(at, node); plain[at] = node; }
            8 if step % 50 == 0 => { open.truncate(at); plain.truncate(at); }
            _ => {}
        }
        assert_eq!(&open[..], &plain[..]);
        // Some changes come in a row, without a question between them.
        if step % 3 == 0 { continue; }
        let expected = walk(&doc, &plain);
        assert_eq!(open.paragraph_in_button_scope(&doc), Ok(expected.0), "step {step}");
        assert_eq!(open.template_open(&doc), Ok(expected.1), "step {step}");
        seen[usize::from(expected.0)][usize::from(expected.1)] = true;
    }
    assert_eq!(seen, [[true; 2]; 2]);
}
