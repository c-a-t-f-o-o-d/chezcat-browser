//! Measurements of drawings in the layout of a page.
use super::*;

struct Page { doc: Document, forms: Forms, geometry: Geometry }

impl Page {
    fn new(body: &str) -> Self {
        let doc = crate::html::parse(&format!("<html><body style='margin:0'>{body}</body></html>"));
        let forms = Forms::new(&doc);
        Self { doc, forms, geometry: Geometry::new(400, 300, 1., &HashMap::new(), HashMap::new(), &Book::empty()) }
    }
    fn node(&self, id: &str) -> usize { (0..self.doc.nodes.len()).find(|&at| self.doc.attr(at, "id") == Some(id)).expect(id) }
    fn place(&mut self, id: &str) -> Option<SvgPlace> {
        let node = self.node(id);
        self.geometry.svg_place(&self.doc, &self.forms, node, &mut usize::MAX.clone(), &mut usize::MAX.clone()).unwrap()
    }
    fn outline(&mut self, node: usize, stroke: bool) -> Option<Arc<SvgOutline>> {
        self.geometry.svg_outline(&self.doc, &self.forms, node, stroke, &mut usize::MAX.clone(), &mut usize::MAX.clone()).unwrap()
    }
}

#[test]
fn svg_places_reach_the_window() {
    let mut page = Page::new("<div style='height:40px'></div><svg style='display:block;margin-left:30px;width:200px;height:100px' viewBox='0 0 100 50'>
        <rect id='a' x='5' width='10' height='20'></rect><g id='b' transform='translate(1 2)'></g></svg><p id='c'>x</p><svg style='display:none'><rect id='d' width='4' height='4'></rect></svg>");
    let place = page.place("a").unwrap();
    assert_eq!((place.near, place.far), ([2., 0., 0., 2., 0., 0.], [2., 0., 0., 2., 30., 40.]));
    assert_eq!(place.area, Some([5., 0., 10., 20.]));
    page.geometry.set_scroll(15);
    assert_eq!(page.place("a").unwrap().far, [2., 0., 0., 2., 30., 25.]);
    let place = page.place("b").unwrap();
    assert_eq!((place.near, place.area), ([2., 0., 0., 2., 2., 4.], None));
    assert!(page.place("c").is_none() && page.place("d").is_none());
}

#[test]
fn svg_answers_follow_changes_and_are_kept_until_then() {
    let mut page = Page::new("<svg width='200' height='100'><rect id='a' width='10' height='20' stroke='red'></rect><rect id='b' width='1' height='2'></rect></svg>");
    let area = |page: &mut Page, id: &str| page.place(id).unwrap().area.unwrap();
    assert_eq!(area(&mut page, "a"), [0., 0., 10., 20.]);
    let node = page.node("a");
    let first = page.outline(node, false).unwrap();
    assert!(Arc::ptr_eq(&first, &page.outline(node, false).unwrap()));
    assert_eq!(area(&mut page, "b"), [0., 0., 1., 2.]);
    assert!(page.geometry.drawing.places.complete);
    let parts = SvgBoxParts { stroke: true, ..SvgBoxParts::FILL };
    let found = page.geometry.svg_box(&page.doc, &page.forms, node, parts, &mut usize::MAX.clone(), &mut usize::MAX.clone()).unwrap();
    assert_eq!(found.map(|found| found.map(|value| (value * 100.).round() / 100.)), Some([-0.5, -0.5, 11., 21.]));
    page.doc.nodes.set_attribute(node, Some(1), crate::html::Attribute::unqualified("width".into(), "40".to_owned()));
    page.geometry.invalidate();
    assert_eq!(area(&mut page, "a"), [0., 0., 40., 20.]);
    assert_eq!(page.outline(node, false).unwrap().length(), 120.);
}

#[test]
fn svg_paths_outside_of_a_drawing_have_a_length() {
    let mut page = Page::new("<svg style='display:none'><path id='a' d='M0 0H30V40' fill='none'></path></svg><p id='c'>x</p>");
    let node = page.node("a");
    let outline = page.outline(node, true).unwrap();
    assert_eq!((outline.length(), outline.point(40.)), (70., Some((30., 10.))));
    assert!(outline.in_stroke((15., 0.4)) && !outline.in_stroke((15., 0.6)) && outline.in_fill((20., 10.)));
    let other = page.node("c");
    assert!(page.outline(other, false).is_none());
}
