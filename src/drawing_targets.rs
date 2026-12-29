//! What a pointer can meet inside of an inline SVG, as plain outlines. The
//! page finds them, and the window looks a point up without the drawing.
//! https://www.w3.org/TR/SVG2/interact.html#PointerEventsProperty

type Point = (f64, f64);

/// One side of an outline, in pixels of the drawing.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Edge {
    pub(crate) from: Point,
    pub(crate) to: Point,
}

impl Edge {
    pub(crate) fn top(&self) -> f64 { self.from.1.min(self.to.1) }
    pub(crate) fn bottom(&self) -> f64 { self.from.1.max(self.to.1) }

    /// Where a line crosses the edge, and whether the edge goes down there.
    pub(crate) fn at(&self, y: f64) -> (f64, i32) {
        let (a, b) = (self.from, self.to);
        (a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1), if b.1 > a.1 { 1 } else { -1 })
    }
}

/// The inside of a path.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Outline {
    /// Ordered by their upper ends.
    pub(crate) edges: Vec<Edge>,
    /// Left, top, right and bottom.
    pub(crate) bounds: [f64; 4],
    pub(crate) even_odd: bool,
}

impl Outline {
    fn contains(&self, (x, y): Point) -> bool {
        let [left, top, right, bottom] = self.bounds;
        if !(x >= left && x < right && y >= top && y < bottom) { return false; }
        let above = self.edges.partition_point(|edge| edge.top() <= y);
        let (mut winding, mut count) = (0, 0);
        for edge in self.edges[..above].iter().filter(|edge| edge.bottom() > y) {
            let (at, delta) = edge.at(y);
            if at <= x {
                winding += delta;
                count += 1;
            }
        }
        if self.even_odd { count % 2 != 0 } else { winding != 0 }
    }
}

/// A step to a part of the drawing.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    Outline(Outline),
    /// Joins that many results before it. Without any it is empty.
    Any(usize),
    /// What that many results before it have in common.
    All(usize),
}

/// A part of the drawing. Clips can refer to clips many times over, so it is
/// a list and not a tree: every step comes after those that it joins.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Area(pub(crate) Vec<Step>);

impl Area {
    pub(crate) fn contains(&self, point: Point) -> bool {
        if let [Step::Outline(outline)] = &self.0[..] { return outline.contains(point); }
        let mut results = Vec::new();
        for step in &self.0 {
            let mut last = |count: usize| results.drain(results.len().saturating_sub(count)..).collect::<Vec<bool>>();
            let result = match step {
                Step::Outline(outline) => outline.contains(point),
                Step::Any(count) => last(*count).contains(&true),
                Step::All(count) => !last(*count).contains(&false),
            };
            results.push(result);
        }
        results.pop().unwrap_or(false)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shape {
    /// The page element that is hit.
    pub(crate) node: usize,
    /// The innermost link around it, as an index into the links.
    pub(crate) link: Option<usize>,
    pub(crate) area: Area,
    /// The innermost clip around it.
    pub(crate) clip: Option<usize>,
    /// The content of a foreign element, which decides about its own hits.
    pub(crate) foreign: bool,
}

/// The targets of one frame of a drawing.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Targets {
    /// In paint order.
    pub(crate) shapes: Vec<Shape>,
    /// Each clip names the clip around it, which comes before it.
    pub(crate) clips: Vec<(Area, Option<usize>)>,
    /// Link elements with their addresses.
    pub(crate) links: Vec<(usize, String)>,
}

impl Targets {
    /// The uppermost shape at a pixel. `inside` tells whether the content of a
    /// foreign element is hit there.
    pub(crate) fn at(&self, x: i32, y: i32, inside: &dyn Fn(usize) -> bool) -> Option<&Shape> {
        let point = (f64::from(x) + 0.5, f64::from(y) + 0.5);
        self.shapes.iter().rev().find(|shape| {
            shape.area.contains(point)
                && std::iter::successors(shape.clip, |&at| self.clips[at].1).all(|at| self.clips[at].0.contains(point))
                && (!shape.foreign || inside(shape.node))
        })
    }

    /// The page element at a pixel, and the link around it with its address.
    pub(crate) fn hit(&self, x: i32, y: i32, inside: &dyn Fn(usize) -> bool) -> Option<(usize, Option<(usize, &str)>)> {
        let shape = self.at(x, y, inside)?;
        Some((shape.node, shape.link.map(|link| (self.links[link].0, self.links[link].1.as_str()))))
    }
}

mod bytes {
    use super::*;
    use crate::wire::{wire, Broken, Input, Wire};
    #[cfg(test)]
    use crate::wire::Pick;

    wire!(struct Edge { from, to });
    wire!(struct Shape { node, link, area, clip, foreign });

    wire!(struct Outline { edges, bounds, even_odd });
    wire!(enum Step { Outline(outline), Any(count), All(count) });
    wire!(struct Area(steps));

    /// Only names of clips and links that exist are read, and no clip can be
    /// around itself.
    impl Wire for Targets {
        fn write(&self, out: &mut crate::wire::Output) { self.shapes.write(out); self.clips.write(out); self.links.write(out); }
        fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
            let targets = Self { shapes: Wire::read(input)?, clips: Wire::read(input)?, links: Wire::read(input)? };
            let known = targets.clips.iter().enumerate().all(|(at, (_, around))| around.is_none_or(|around| around < at))
                && targets.shapes.iter().all(|shape| shape.clip.is_none_or(|clip| clip < targets.clips.len())
                    && shape.link.is_none_or(|link| link < targets.links.len()));
            if known { Ok(targets) } else { Err(Broken::Value) }
        }
        #[cfg(test)]
        fn any(pick: &mut Pick) -> Self {
            let below = |pick: &mut Pick, count: usize| (count > 0 && bool::any(pick)).then(|| pick.below(count));
            let links: Vec<(usize, String)> = Wire::any(pick);
            let mut clips: Vec<(Area, Option<usize>)> = Vec::new();
            for at in 0..pick.below(3) { clips.push((Wire::any(pick), below(pick, at))); }
            let shapes = (0..pick.below(3)).map(|_| Shape {
                node: Wire::any(pick), link: below(pick, links.len()), area: Wire::any(pick), clip: below(pick, clips.len()), foreign: Wire::any(pick),
            }).collect();
            Self { shapes, clips, links }
        }
    }

    #[cfg(test)]
    fn square(left: f64, top: f64, size: f64) -> Step {
        let (right, bottom) = (left + size, top + size);
        let edges = vec![Edge { from: (left, bottom), to: (left, top) }, Edge { from: (right, top), to: (right, bottom) }];
        Step::Outline(Outline { edges, bounds: [left, top, right, bottom], even_odd: false })
    }

    #[test]
    fn areas_join_and_meet_in_order() {
        // Two squares together, of which a third one shows a part.
        let area = Area(vec![square(0., 0., 4.), square(10., 0., 4.), Step::Any(2), square(2., 0., 10.), Step::All(2)]);
        assert_eq!([1.5, 3.5, 5.5, 11.5, 13.5].map(|x| area.contains((x, 1.5))), [false, true, false, true, false]);
        assert!(!Area(vec![square(0., 0., 4.), Step::Any(0), Step::All(2)]).contains((1., 1.)));
        assert!(!Area::default().contains((0., 0.)) && !Area(vec![Step::Any(0)]).contains((0., 0.)));
        // Steps that ask for more results than there are take what there is.
        assert!(Area(vec![square(0., 0., 4.), Step::Any(usize::MAX)]).contains((1., 1.)));
    }

    #[test]
    fn targets_that_name_missing_parts_are_refused() {
        let area = || Area(vec![square(0., 0., 1.)]);
        let shape = |link, clip| Shape { node: 1, link, area: area(), clip, foreign: false };
        let read = |targets: Targets| {
            let mut bytes = crate::wire::Output::new();
            targets.write(&mut bytes);
            Targets::read(&mut Input::new(&bytes)).map(|read| assert_eq!(read, targets)).err()
        };
        let links = || vec![(5, "a".to_owned())];
        assert_eq!(read(Targets { shapes: vec![shape(Some(0), Some(1))], clips: vec![(area(), None), (area(), Some(0))], links: links() }), None);
        assert_eq!(read(Targets { shapes: vec![shape(Some(1), None)], clips: vec![], links: links() }), Some(Broken::Value));
        assert_eq!(read(Targets { shapes: vec![shape(None, Some(0))], clips: vec![], links: links() }), Some(Broken::Value));
        // A clip around itself would never end.
        assert_eq!(read(Targets { shapes: vec![], clips: vec![(area(), Some(0))], links: links() }), Some(Broken::Value));
    }
}
