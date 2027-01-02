//! Drawings at fixed document times. The expected places and colors follow
//! from the authored values and the timing model of SMIL 3.
use super::*;
use std::cell::RefCell;

const RED: u32 = 0xffff0000;

/// A drawing of 100 by 20 pixels that keeps its timeline between times.
struct Film(String, RefCell<Option<Timeline>>);

impl Film {
    fn new(body: &str) -> Self {
        Self(format!("<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' width='100' height='20'>{body}</svg>"), RefCell::new(None))
    }
    /// A red bar of 10 pixels with the given animation elements inside.
    fn bar(animations: &str) -> Self {
        Self::new(&format!("<rect id='bar' width='10' height='20' fill='red'>{animations}</rect>"))
    }
    fn at(&self, time: f64) -> Bitmap {
        let playhead = Some(animation::Playhead { timeline: &self.1, time });
        match rasterize(self.0.as_bytes(), Target { playhead, ..Target::default() }, None, &|| Ok(())) {
            Ok(SvgRaster::Painted(bitmap)) => bitmap,
            Ok(SvgRaster::Empty(..)) => panic!("empty: {}", self.0),
            Err(error) => panic!("{error}: {}", self.0),
        }
    }
    /// Where the red pixels of the middle row begin and how many there are.
    fn red(&self, time: f64) -> Option<(usize, usize)> {
        let image = self.at(time);
        let row = &image.pixels[10 * image.width..11 * image.width];
        let first = row.iter().position(|pixel| *pixel == RED)?;
        Some((first, row.iter().filter(|pixel| **pixel == RED).count()))
    }
    fn left(&self, time: f64) -> usize {
        self.red(time).unwrap_or_else(|| panic!("nothing red at {time}: {}", self.0)).0
    }
    fn color(&self, time: f64) -> u32 { self.at(time).pixels[1005] }
    fn next(&self) -> Option<f64> { self.1.borrow().as_ref().and_then(Timeline::next) }
}

#[test]
fn svg_animation_moves_an_attribute_between_its_begin_and_end() {
    let film = Film::bar("<animate attributeName='x' from='10' to='50' begin='1s' dur='4s'/>");
    assert_eq!([0., 0.999, 1., 2., 3., 4.5, 5., 9.].map(|time| film.left(time)), [0, 0, 10, 20, 30, 45, 0, 0]);
    let frozen = Film::bar("<animate attributeName='x' from='10' to='50' dur='4s' fill='freeze'/>");
    assert_eq!([0., 2., 4., 100.].map(|time| frozen.left(time)), [10, 30, 50, 50]);
    // Going back shows what was there before.
    assert_eq!([1., 0.].map(|time| frozen.left(time)), [20, 10]);
    // An image without a clock shows the document without animation.
    let still = super::decode(frozen.0.as_bytes(), &|| Ok(())).unwrap();
    assert_eq!(still.pixels[1000], RED);
}

#[test]
fn svg_animation_clock_values_and_errors() {
    for (dur, expected) in [("2s", 50), ("2", 50), ("2000ms", 50), ("00:02", 50), ("00:00:02.0", 50), (" 2s ", 50), (".5s", 0),
        ("0.05min", 34), ("-2s", 0), ("2 s", 0), ("two", 0), ("00:61", 0)] {
        let film = Film::bar(&format!("<animate attributeName='x' from='0' to='100' dur='{dur}'/>"));
        let left = film.at(1.).pixels[1000..1100].iter().position(|pixel| *pixel == RED).unwrap();
        assert_eq!(left, expected, "{dur}");
    }
}

#[test]
fn svg_animation_repeats_accumulates_and_ends() {
    let film = Film::bar("<animate attributeName='x' from='0' to='20' dur='1s' repeatCount='2.5' fill='freeze'/>");
    assert_eq!([0.5, 1., 1.75, 2.25, 2.5, 7.].map(|time| film.left(time)), [10, 0, 15, 5, 10, 10]);
    let whole = Film::bar("<animate attributeName='x' from='0' to='20' dur='1s' repeatCount='3' accumulate='sum' fill='freeze'/>");
    assert_eq!([0.5, 1., 1.5, 2.5, 3., 9.].map(|time| whole.left(time)), [10, 20, 30, 50, 60, 60]);
    let forever = Film::bar("<animate attributeName='x' from='0' to='20' dur='1s' repeatCount='indefinite'/>");
    assert_eq!(forever.left(86_400.5), 10);
    let total = Film::bar("<animate attributeName='x' from='0' to='20' dur='1s' repeatDur='1.5s'/>");
    assert_eq!([1.25, 1.5].map(|time| total.left(time)), [5, 0]);
    let cut = Film::bar("<animate attributeName='x' from='0' to='20' dur='1s' repeatCount='indefinite' end='1.5s' fill='freeze'/>");
    assert_eq!([1.25, 1.5, 4.].map(|time| cut.left(time)), [5, 10, 10]);
    let short = Film::bar("<animate attributeName='x' from='0' to='80' dur='4s' max='1s' fill='freeze'/>");
    assert_eq!([0.5, 3.].map(|time| short.left(time)), [10, 20]);
}

#[test]
fn svg_animation_begins_follow_lists_and_other_elements() {
    let film = Film::new("<rect width='10' height='20' fill='red'>
        <animate id='there' attributeName='x' values='0;40' dur='2s' begin='0s;back.end+1s' fill='freeze'/>
        <animate id='back' attributeName='x' values='40;0' dur='2s' begin='there.end' fill='freeze'/></rect>");
    // A cycle of five seconds.
    for turn in [0., 5., 5000.] {
        assert_eq!([0.5, 1., 2.5, 3., 4.5].map(|time| film.left(turn + time)), [10, 20, 30, 20, 0], "{turn}");
    }
    let early = Film::bar("<animate id='a' attributeName='y' to='0' begin='3s' dur='1s'/><set attributeName='x' to='30' begin='a.begin-1s' dur='1s'/>");
    // The begin of the other element is known while it waits.
    assert_eq!([1.5, 2., 2.5, 3.5].map(|time| early.left(time)), [0, 30, 30, 0]);
    let negative = Film::bar("<animate attributeName='x' from='0' to='40' begin='-1s' dur='4s'/>");
    assert_eq!([0., 1.].map(|time| negative.left(time)), [10, 20]);
    let over = Film::bar("<set attributeName='x' to='40' begin='-3s' dur='2s' fill='freeze'/>");
    assert_eq!(over.left(1.), 0);
    // Events and indefinite begins wait for something that has not happened.
    for begin in ["indefinite", "click", "bar.click", "missing.end", "nonsense("] {
        let film = Film::bar(&format!("<set attributeName='x' to='40' begin='{begin}'/>"));
        assert_eq!((film.left(5.), film.next()), (0, None), "{begin}");
    }
    let ended = Film::bar("<set id='a' attributeName='y' to='0' begin='2s' dur='1s'/><set attributeName='x' to='40' end='a.begin'/>");
    assert_eq!([1., 2.].map(|time| ended.left(time)), [40, 0]);
}

#[test]
fn svg_animation_restarts() {
    let film = |restart: &str| Film::bar(&format!("<animate attributeName='x' from='0' to='40' begin='0s;1s;5s' dur='4s' restart='{restart}'/>"));
    let (always, idle, never) = (film("always"), film("whenNotActive"), film("never"));
    assert_eq!([0.5, 2., 4.5, 6.].map(|time| always.left(time)), [5, 10, 35, 10]);
    assert_eq!([0.5, 2., 4.5, 6.].map(|time| idle.left(time)), [5, 20, 0, 10]);
    assert_eq!([0.5, 2., 4.5, 6.].map(|time| never.left(time)), [5, 20, 0, 0]);
}

#[test]
fn svg_animation_calculation_modes() {
    let bar = |attributes: &str| Film::bar(&format!("<animate attributeName='x' dur='4s' {attributes}/>"));
    let at = |film: &Film| [0., 0.5, 1., 2., 3., 3.9].map(|time| film.left(time));
    assert_eq!(at(&bar("values='0;40;60'")), [0, 10, 20, 40, 50, 59]);
    assert_eq!(at(&bar("values='0;40;60;' keyTimes='0;.25;1'")), [0, 20, 40, 47, 54, 60]);
    assert_eq!(at(&bar("values='0;40;60' calcMode='paced'")), [0, 8, 15, 30, 45, 59]);
    assert_eq!(at(&bar("values='0;40;60' calcMode='discrete'")), [0, 0, 0, 40, 60, 60]);
    assert_eq!(at(&bar("values='0;40;60' calcMode='discrete' keyTimes='0;.1;.6'")), [0, 40, 40, 40, 60, 60]);
    // The curve of ease-in-out is symmetric, and slow at both ends.
    let eased = bar("values='0;80' calcMode='spline' keyTimes='0;1' keySplines='.42 0 .58 1'");
    assert_eq!([0., 1., 2., 3.].map(|time| eased.left(time)), [0, 11, 40, 70]);
    // Errors in the lists leave the element without an effect.
    for wrong in ["values='10;40;60' keyTimes='0;1'", "values='10;40' keyTimes='0;.5'", "values='10;40' keyTimes='.5;1'", "values='10;40;60' keyTimes='0;.8;.5'",
        "values='10;40' calcMode='spline'", "values='10;40' calcMode='spline' keySplines='0 0 1 2'", "values=''", ""] {
        assert_eq!(bar(wrong).left(2.), 0, "{wrong}");
    }
}

#[test]
fn svg_animation_adds_to_the_value_below() {
    let film = |animations: &str| Film::new(&format!("<rect x='20' width='10' height='20' fill='red'>{animations}</rect>"));
    assert_eq!(film("<animate attributeName='x' by='20' dur='2s'/>").left(1.), 30);
    assert_eq!(film("<animate attributeName='x' from='10' by='20' dur='2s'/>").left(1.), 20);
    assert_eq!(film("<animate attributeName='x' to='40' dur='2s'/>").left(1.), 30);
    assert_eq!(film("<animate attributeName='x' from='0' to='20' additive='sum' dur='2s'/>").left(1.), 30);
    // The element that began last applies on top of the others.
    assert_eq!(film("<animate attributeName='x' by='20' begin='1s' dur='2s'/><set attributeName='x' to='50'/>").left(2.), 60);
    assert_eq!(film("<set attributeName='x' to='50' begin='1s'/><animate attributeName='x' by='20' dur='4s'/>").left(2.), 50);
}

#[test]
fn svg_animation_mixes_colors_lists_and_paths() {
    let color = |attributes: &str| Film::new(&format!("<rect width='100' height='20' style='fill: blue'><animate attributeName='fill' dur='2s' {attributes}/></rect>"));
    // An animated value wins over the declarations of the element.
    assert_eq!([0., 1.].map(|time| color("from='red' to='#0f0'").color(time)), [RED, 0xff808000]);
    assert_eq!(color("from='rgb(255,0,0)' to='none'").color(0.5), RED);
    assert_eq!(color("to='red'").color(1.), 0xff800080);
    let opacity = Film::new("<rect width='100' height='20' fill='red'><animate attributeName='opacity' values='1;0' dur='2s'/></rect>");
    assert_eq!([0., 1.].map(|time| opacity.color(time) >> 24), [255, 128]);
    let points = Film::new("<polygon fill='red' points='0,0 10,0 10,20 0,20'><animate attributeName='points' dur='2s' to='40 0 50 0 50 20 40 20'/></polygon>");
    assert_eq!(points.red(1.), Some((20, 10)));
    let path = Film::new("<path fill='red'><animate attributeName='d' dur='2s' from='M0 0h10v20h-10z' to='M 40,0 h 30 v 20 h -30 z'/></path>");
    assert_eq!(path.red(1.), Some((20, 20)));
    let other = Film::new("<path fill='red'><animate attributeName='d' dur='2s' from='M0 0h10v20h-10z' to='M40 0H70V20H40z'/></path>");
    assert_eq!([0.5, 1.5].map(|time| other.red(time)), [Some((0, 10)), Some((40, 30))]);
    let units = Film::bar("<animate attributeName='width' from='0' to='40%' dur='2s'/>");
    assert_eq!(units.red(1.), Some((0, 20)));
    let words = Film::bar("<animate attributeName='display' values='inline;none' dur='2s'/>");
    assert_eq!([0.5, 1.5].map(|time| words.red(time)), [Some((0, 10)), None]);
    let stop = Film::new("<linearGradient id='g'><stop stop-color='red'><animate attributeName='stop-color' to='blue' dur='2s'/></stop></linearGradient>
        <rect width='100' height='20' fill='url(#g)'/>");
    assert_eq!([0., 2., 1.].map(|time| stop.color(time)), [RED, RED, 0xff800080]);
}

#[test]
fn svg_animation_transforms() {
    let film = |own: &str, attributes: &str| Film::new(&format!("<rect width='10' height='20' fill='red' transform='{own}'>
        <animateTransform attributeName='transform' dur='2s' {attributes}/></rect>"));
    assert_eq!(film("translate(5)", "type='translate' from='0' to='40'").left(1.), 20);
    assert_eq!(film("translate(5)", "type='translate' from='0 0' to='40 0' additive='sum'").left(1.), 25);
    assert_eq!(film("translate(5)", "type='translate' by='40'").left(1.), 25);
    assert_eq!(film("", "type='scale' from='1' to='3'").red(1.), Some((0, 20)));
    // A quarter turn about the middle of the picture moves the bar to the right.
    let turned = Film::new("<rect x='40' y='5' width='10' height='10' fill='red'><animateTransform attributeName='transform' type='rotate' from='0 50 10' to='360 50 10' dur='4s' repeatCount='indefinite'/></rect>");
    assert_eq!([0., 2., 6.].map(|time| turned.left(time)), [40, 50, 50]);
    assert_eq!(film("translate(5)", "type='sideways' from='0' to='40'").left(1.), 5);
    let plain = Film::bar("<animate attributeName='transform' from='translate(0)' to='translate(40)' dur='2s'/>");
    assert_eq!(plain.left(1.), 0);
    // Both names stand for the transform of a gradient or pattern.
    for (tag, key) in [("linearGradient", "gradientTransform"), ("linearGradient", "transform"), ("pattern", "patternTransform"), ("pattern", "transform")] {
        let content = if tag == "pattern" { "<rect width='10' height='20' fill='red'/>" } else { "<stop offset='.5' stop-color='red'/><stop offset='.5' stop-color='blue'/>" };
        let film = Film::new(&format!("<{tag} id='g' gradientUnits='userSpaceOnUse' x2='20' patternUnits='userSpaceOnUse' width='100' height='20'>{content}
            <animateTransform attributeName='{key}' type='scale' from='1' to='5' dur='2s'/></{tag}><rect width='100' height='20' fill='url(#g)'/>"));
        assert_eq!([0., 1., 3.].map(|time| film.red(time)), [Some((0, 10)), Some((0, 30)), Some((0, 10))], "{tag} {key}");
    }
}

#[test]
fn svg_animation_moves_along_paths() {
    let film = |attributes: &str, inner: &str| Film::new(&format!("<path id='way' d='M0 0H40V0H80' fill='none'/>
        <rect x='5' width='10' height='20' fill='red' transform='translate(5)'><animateMotion dur='4s' {attributes}>{inner}</animateMotion></rect>"));
    assert_eq!([0., 1., 2.].map(|time| film("path='M0 0H40H80'", "").left(time)), [10, 30, 50]);
    assert_eq!(film("", "<mpath href='#way'/>").left(2.), 50);
    assert_eq!(film("", "<mpath xlink:href='#way'/>").left(1.), 30);
    assert_eq!(film("values='0,0;20,0;80,0'", "").left(2.), 50);
    // Vertices are equally far apart in time without the constant pace.
    assert_eq!(film("values='0,0;20,0;80,0' calcMode='linear'", "").left(2.), 30);
    assert_eq!(film("path='M0 0H20H80' calcMode='linear'", "").left(2.), 30);
    assert_eq!(film("path='M0 0H80' calcMode='linear' keyPoints='0;1;.5' keyTimes='0;.5;1'", "").left(2.), 90);
    assert_eq!(film("from='0,0' to='40,0'", "").left(2.), 30);
    assert_eq!(film("by='40,0'", "").left(2.), 30);
    assert_eq!(film("", "<mpath href='#missing'/>").left(2.), 10);
    // Along a line that goes down, the bar lies on its side.
    let turned = Film::new("<rect x='0' y='-60' width='20' height='10' fill='red'><animateMotion dur='4s' rotate='auto' path='M0 0V10'/></rect>");
    assert_eq!(turned.red(2.), Some((50, 10)));
}

#[test]
fn svg_animation_targets() {
    let named = Film::new("<rect id='bar' width='10' height='20' fill='red'/><set href='#bar' attributeName='x' to='40'/>");
    assert_eq!(named.left(0.), 40);
    let missing = Film::new("<g><rect width='10' height='20' fill='red'><set href='#nothing' attributeName='x' to='40'/></rect></g>");
    assert_eq!(missing.left(0.), 0);
    // Both the definition and its copies move.
    let copied = Film::new("<defs><rect id='bar' width='10' height='20' fill='red'><set attributeName='width' to='30'/></rect></defs><use href='#bar' x='40'/>");
    assert_eq!(copied.red(0.), Some((40, 30)));
    let inherited = Film::new("<g fill='blue'><animate attributeName='fill' values='red' dur='1s'/><rect width='10' height='20'/></g>");
    assert_eq!((inherited.red(0.5), inherited.red(1.5)), (Some((0, 10)), None));
    let gone = Film::bar("<discard begin='1s'/>");
    assert_eq!((gone.red(0.5), gone.red(1.)), (Some((0, 10)), None));
}

#[test]
fn svg_animation_tells_when_it_changes_next() {
    let next = |body: &str, time: f64| { let film = Film::bar(body); film.at(time); film.next() };
    assert_eq!(next("", 0.), None);
    let slide = "<animate attributeName='x' from='0' to='40' begin='1s' dur='2s'/>";
    assert_eq!([0., 1.5, 3.].map(|time| next(slide, time)), [Some(1.), Some(1.5), None]);
    let steps = "<animate attributeName='x' values='0;20;40;60' calcMode='discrete' dur='4s' repeatCount='indefinite'/>";
    assert_eq!([0., 1.5, 3.2, 4.1].map(|time| next(steps, time)), [Some(1.), Some(2.), Some(4.), Some(5.)]);
    assert_eq!(next("<set attributeName='x' to='40'/>", 1.), None);
    assert_eq!(next("<set attributeName='x' to='40' dur='3s'/>", 1.), Some(3.));
}

#[test]
fn svg_animation_work_is_bounded() {
    let endless = Film::bar("<set id='a' attributeName='x' to='1' dur='.001s' begin='0s;b.end'/><set id='b' attributeName='x' to='2' dur='.001s' begin='a.end'/>");
    let playhead = |time| Some(animation::Playhead { timeline: &endless.1, time });
    let draw = |time| rasterize(endless.0.as_bytes(), Target { playhead: playhead(time), ..Target::default() }, None, &|| Ok(()));
    assert!(draw(10.).is_ok());
    assert!(draw(1e6).err().unwrap().contains("interval limit"));
}

fn file(body: &str) -> super::super::DecodedImage {
    super::super::decode_asset_checked(Film::new(body).0.as_bytes(), &|| Ok(())).unwrap()
}

#[test]
fn svg_files_keep_their_source_when_they_move() {
    let image = file("<rect width='10' height='20' fill='red'><animate attributeName='x' from='20' to='60' dur='4s' repeatCount='indefinite'/></rect>");
    let red = |bitmap: &Bitmap| bitmap.pixels[1000..1100].iter().position(|pixel| *pixel == RED);
    assert_eq!(red(&image.bitmap), Some(20));
    let animation = image.animation.unwrap();
    assert_eq!((animation.frames.len(), animation.plays), (1, None));
    assert!(std::sync::Arc::ptr_eq(&animation.frames[0].bitmap, &image.bitmap));
    let (film, timeline) = (animation.film.as_ref().unwrap(), RefCell::new(None));
    assert_eq!([0., 1., 2., 5.].map(|time| red(&film.frame(time, &timeline, &|| Ok(())).unwrap())), [Some(20), Some(30), Some(40), Some(30)]);
    assert!(film.frame(1., &timeline, &|| Err("Stopped.".into())).is_err());
    // A begin in the future keeps the file as well.
    assert!(file("<rect width='9' height='9'><set attributeName='x' to='5' begin='9s'/></rect>").animation.unwrap().film.as_ref().unwrap().moves());
}

#[test]
fn svg_files_that_never_change_have_no_animation() {
    // What applies from the begin is part of the only frame.
    let set = file("<rect width='10' height='20' fill='red'><set attributeName='x' to='40'/></rect>");
    let moves = |image: &super::super::DecodedImage| image.animation.as_ref().unwrap().film.as_ref().unwrap().moves();
    assert!(!moves(&set));
    assert_eq!(set.bitmap.pixels[1040], RED);
    for body in ["", "<rect width='9' height='9'/>", "<!-- <animate/> --><rect width='9' height='9'/>", "<settings/><g id='animate'/>",
        "<rect width='9' height='9'><set attributeName='x' to='5' begin='click'/></rect>", "<animate attributeName='x' to='5'/>"] {
        assert!(!moves(&file(body)), "{body}");
    }
    assert!(super::super::decode_asset_checked(b"<svg xmlns='http://www.w3.org/2000/svg' width='0' height='5'><set/></svg>", &|| Ok(())).is_err());
}

const LIME: u32 = 0xff00ff00;

/// One pixel that is red and then lime, for 100 milliseconds each. Zero
/// repeats without an end.
fn blinker(plays: Option<u8>) -> String {
    let mut data = b"GIF89a\x01\0\x01\0\x80\0\0\xff\0\0\0\xff\0".to_vec();
    if let Some(plays) = plays { data.extend(b"!\xff\x0bNETSCAPE2.0\x03\x01"); data.extend([plays, 0, 0]); }
    for code in [0x44, 0x4c] {
        data.extend(b"!\xf9\x04\0\x0a\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02");
        data.extend([code, 1, 0]);
    }
    data.push(b';');
    format!("data:image/gif,{}", data.iter().map(|byte| format!("%{byte:02X}")).collect::<String>())
}
fn embedded(body: &str) -> String {
    let source = format!("<svg xmlns='http://www.w3.org/2000/svg' width='10' height='20'>{body}</svg>");
    format!("data:image/svg+xml,{}", source.bytes().map(|byte| format!("%{byte:02X}")).collect::<String>())
}

#[test]
fn svg_animation_shows_the_frames_of_embedded_pictures() {
    let picture = |href: &str| format!("<image width='20' height='20' href='{href}'/>");
    let film = Film::new(&picture(&blinker(Some(0))));
    for (time, color, next) in [(0., RED, 0.1), (0.09, RED, 0.1), (0.1, LIME, 0.2), (0.2, RED, 0.3), (7.35, LIME, 7.4), (0., RED, 0.1)] {
        assert_eq!((film.color(time), film.next()), (color, Some(next)), "{time}");
    }
    let once = Film::new(&picture(&blinker(None)));
    assert_eq!([(once.color(0.15), once.next()), (once.color(5.), once.next())], [(LIME, Some(0.2)), (LIME, None)]);
    // A drawing without a clock shows the first frame.
    assert_eq!(super::decode(film.0.as_bytes(), &|| Ok(())).unwrap().pixels[1005], RED);
    // The picture of a filter moves as well, and one that nobody sees waits.
    let filter = Film::new(&format!("<filter id='f' x='0' y='0' width='1' height='1' color-interpolation-filters='sRGB'><feImage href='{}'/></filter><rect width='20' height='20' filter='url(#f)'/>", blinker(Some(0))));
    assert_eq!((filter.color(0.), filter.color(0.1), filter.next()), (RED, LIME, Some(0.2)));
    let hidden = Film::new(&format!("<g display='none'>{}</g>", picture(&blinker(Some(0)))));
    assert_eq!((hidden.color(0.), hidden.next()), (0, None));
}

#[test]
fn svg_animation_runs_embedded_documents_at_the_same_time() {
    let slide = "<rect width='2' height='20' fill='red'><animate attributeName='x' from='0' to='8' dur='4s' fill='freeze'/></rect>";
    let inner = embedded(slide);
    let film = Film::new(&format!("<image id='i' width='10' height='20' href='{inner}'/><use href='#i' x='50'/>"));
    for (time, left) in [(0., 0), (1., 2), (2., 4), (4., 8), (9., 8), (1., 2)] {
        let image = film.at(time);
        let reds: Vec<usize> = (0..100).filter(|&x| image.pixels[1000 + x] == RED).collect();
        assert_eq!(reds, [left, left + 1, left + 50, left + 51], "{time}");
        assert_eq!(film.next().is_some(), time < 4., "{time}");
    }
    // Two levels, with a picture file inside.
    let deep = Film::new(&format!("<image width='10' height='20' href='{}'/>", embedded(&format!("<image width='10' height='20' href='{}'/>", blinker(Some(0))))));
    assert_eq!((deep.color(0.), deep.color(0.1), deep.next()), (RED, LIME, Some(0.2)));
    // An animated address shows another picture.
    let other = Film::new(&format!("<image width='20' height='20' href='{}'><set attributeName='href' to='{}' begin='1s'/></image>", blinker(None), embedded("<rect width='10' height='20' fill='blue'/>")));
    assert_eq!([0., 0.5, 1.].map(|time| other.at(time).pixels[1010]), [RED, LIME, 0xff0000ff]);
}

#[test]
fn svg_files_with_moving_pictures_move() {
    let file = |body: &str| super::super::decode_asset_checked(format!("<svg xmlns='http://www.w3.org/2000/svg' width='20' height='20'>{body}</svg>").as_bytes(), &|| Ok(())).unwrap();
    let moving = file(&format!("<image width='20' height='20' href='{}'/>", blinker(Some(0))));
    assert_eq!(moving.bitmap.pixels[0], RED);
    let timeline = RefCell::new(None);
    let shown = moving.animation.as_ref().and_then(|animation| animation.film.as_ref()).unwrap().frame(0.1, &timeline, &|| Ok(())).unwrap();
    assert_eq!(shown.pixels[0], LIME);
    assert!(file(&format!("<image width='20' height='20' href='{}'/>", embedded("<rect width='9' height='9'/>"))).animation.is_some_and(|animation| !animation.film.as_ref().unwrap().moves()));
    assert!(data_moves(&blinker(None)) && !data_moves(&embedded("<rect/>")) && !data_moves("data:image/jpeg,GIF89a") && !data_moves("data:,"));
}

#[test]
fn svg_animation_stays_below_important_rules() {
    const BLUE: u32 = 0xff0000ff;
    let color = |sheet: &str, attributes: &str| Film::new(&format!("<style>{sheet}</style><rect id='bar' width='10' height='20' fill='blue' {attributes}>
        <set attributeName='fill' to='red'/></rect>")).color(1.);
    assert_eq!(color("", ""), RED);
    assert_eq!(color("rect{fill:lime}", "style='fill:lime'"), RED);
    assert_eq!(color("rect{fill:lime!important}", "style='fill:blue'"), LIME);
    assert_eq!(color("rect{fill:lime}", "style='fill:blue!important'"), BLUE);
    assert_eq!(color("rect{fill:bogus!important;stroke:none!important}", ""), RED);
    assert_eq!(color("g rect{fill:lime!important}", ""), RED);
    let width = |rule: &str| Film::new(&format!("<style>#bar{{{rule}}}</style><rect id='bar' width='10' height='20' fill='red'><animate attributeName='width' to='90' dur='2s'/></rect>")).red(1.).unwrap().1;
    assert_eq!([width(""), width("width:30px"), width("width:30px!important")], [50, 60, 30]);
}

#[test]
fn svg_animation_starts_from_the_rules_of_its_file() {
    let bar = |sheet: &str, style: &str, animation: &str| {
        let film = Film::new(&format!("<style>{sheet}</style><rect id='bar' width='10' height='20' fill='red' style='{style}'>{animation}</rect>"));
        film.red(1.).unwrap().1
    };
    let by = "<animate attributeName='width' by='40' dur='2s'/>";
    assert_eq!(bar("", "", by), 30);
    assert_eq!(bar("rect{width:20px}", "", by), 40);
    assert_eq!(bar("#bar{width:20px}rect{width:50px}", "", by), 40);
    assert_eq!(bar("rect{width:20px}", "width:5px", by), 25);
    assert_eq!(bar("rect{width:bogus}", "", by), 30);
    // The media of the sheet apply, and other sizes do not.
    assert_eq!(bar("@media (width:100px){rect{width:20px}}@media (width:9px){rect{width:60px}}", "", by), 40);
}

/// 2000-01-01T00:00:00Z, when the time of a schedule is zero.
const MILLENNIUM: f64 = 946_684_800_000.;

/// A schedule of `(id, begin, end, dur, repeatCount)` that keeps its log.
fn schedule(elements: &[(&str, &str, Option<&str>, Option<&str>, Option<&str>)]) -> timing::Schedule {
    let mut out = timing::Schedule::new(elements.iter().map(|&(_, begin, end, dur, count)| (timing::Timing::read(|key| match key {
        "begin" => Some(begin), "end" => end, "dur" => dur, "repeatCount" => count, _ => None,
    }), timing::Given::default())), &|id| elements.iter().position(|element| element.0 == id), MILLENNIUM);
    out.log_after(f64::NEG_INFINITY);
    out
}
fn told(schedule: &mut timing::Schedule, time: f64) -> Vec<(f64, usize, timing::Cue)> {
    schedule.advance(time, &mut || Ok(())).unwrap();
    schedule.take_log()
}

#[test]
fn schedule_tells_what_happened_once() {
    use timing::Cue::{Begin, End, Repeat};
    let mut film = schedule(&[("a", "1s", None, Some("1s"), Some("3")), ("b", "a.repeat(2)+500ms", Some("a.end"), None, None)]);
    assert_eq!(told(&mut film, 2.5), [(1., 0, Begin), (2., 0, Repeat(1))]);
    assert_eq!(told(&mut film, 2.5), []);
    assert_eq!(told(&mut film, 9.), [(3., 0, Repeat(2)), (3.5, 1, Begin), (4., 0, End), (4., 1, End)]);
    // What is counted again is not told again.
    assert!(film.give(0, false, 0.5));
    assert_eq!(told(&mut film, 9.).iter().filter(|entry| entry.1 == 1).count(), 0);
    // A long time tells about the last repetition only.
    let mut film = schedule(&[("a", "0s", None, Some("1ms"), Some("indefinite"))]);
    assert_eq!(told(&mut film, 100.0005), [(0., 0, Begin), (100., 0, Repeat(100_000))]);
}

#[test]
fn schedule_takes_begins_and_ends_from_outside() {
    use timing::Cue::{Begin, End};
    let mut film = schedule(&[("a", "indefinite", Some("click"), Some("5s"), None), ("b", "a.begin+1s", None, Some("1s"), None)]);
    assert_eq!((told(&mut film, 2.), film.start(0), film.live(0)), (vec![], None, false));
    assert!(!film.give(0, true, 2.), "nothing runs that could end");
    assert!(film.give(0, false, 2.));
    assert_eq!(told(&mut film, 2.), [(2., 0, Begin)]);
    assert_eq!((film.start(0), film.start(1), film.upcoming()), (Some(2.), Some(3.), Some(3.)));
    assert!(film.give(0, true, 3.5));
    assert_eq!(told(&mut film, 4.), [(3., 1, Begin), (3.5, 0, End), (4., 1, End)]);
    // A begin in the past moves what depends on it, as long as it is not over.
    assert!(film.give(0, false, 3.75));
    assert_eq!((told(&mut film, 4.), film.start(0), film.start(1)), (vec![(3.75, 0, Begin)], Some(3.75), Some(4.75)));
}

#[test]
fn svg_animation_starts_from_the_path_of_a_style_sheet() {
    // The property gives the first path, and an animated value is above it.
    let film = Film::new("<path d='M0 0H1V20H0Z' fill='red' style='d:path(\"M0 0H20V20H0Z\")'><animate attributeName='d' to='M0 0H40V20H0Z' dur='2s'/></path>");
    assert_eq!([0., 1.].map(|time| film.red(time)), [Some((0, 20)), Some((0, 30))]);
    assert_eq!(film.red(3.), Some((0, 20)));
    let film = Film::new("<path d='M0 0H1V20H0Z' fill='red' style='d:path(\"M0 0H20V20H0Z\")!important'><animate attributeName='d' to='M0 0H40V20H0Z' dur='2s'/></path>");
    assert_eq!(film.red(1.), Some((0, 20)));
}

#[test]
fn svg_animation_moves_along_the_path_of_a_style_sheet() {
    let film = Film::new("<path id='way' d='M0 0H1' style='d:path(\"M0 0H40\")'/><rect width='10' height='20' fill='red'><animateMotion dur='2s'><mpath href='#way'/></animateMotion></rect>");
    assert_eq!([0., 1.].map(|time| film.red(time)), [Some((0, 10)), Some((20, 10))]);
}

#[test]
fn svg_files_say_what_they_have_of_a_size() {
    use super::super::natural_size::Extent;
    for (attributes, expected) in [
        ("width='40' height='30'", Extent::Whole),
        ("width='40' height='30' viewBox='0 0 9 3'", Extent::Whole),
        ("width='4em' viewBox='0 0 9 3'", Extent::Whole),
        ("viewBox='0 0 9 3'", Extent::Shape(3.)),
        ("viewBox='0 0 10.1 3.2'", Extent::Shape(3.15625)),
        ("viewBox='0 0 9 3' width='100%' height='100%'", Extent::Shape(3.)),
        ("viewBox='0 0 9 3' width='auto'", Extent::Shape(3.)),
        ("", Extent::Sides([false; 2])),
        ("viewBox='0 0 0 3'", Extent::Sides([false; 2])),
        ("width='100%' height='4'", Extent::Sides([false, true])),
        ("style='width:9px'", Extent::Sides([true, false])),
    ] {
        for body in ["<rect width='9' height='9'/>", "<rect width='9' height='9'><animate attributeName='x' to='5' dur='9s'/></rect>"] {
            let source = format!("<svg xmlns='http://www.w3.org/2000/svg' {attributes}>{body}</svg>");
            let file = super::super::decode_asset_checked(source.as_bytes(), &|| Ok(())).unwrap();
            assert_eq!(file.animation.unwrap().film.as_ref().unwrap().extent(), expected, "{attributes}");
        }
    }
}

#[test]
fn a_value_with_a_substitution_is_no_start_for_an_animation() {
    // The attribute stands in for it, whichever function brings the other text.
    for style in ["", "x:var(--none, 30px)", "x:env(none, 30px)", "x:ENV(none, 30px)", "x:calc(1px + env(none, 30px))"] {
        let film = Film::new(&format!("<rect width='10' height='20' fill='red' x='10' style='{style}'><animate attributeName='x' to='50' dur='4s'/></rect>"));
        assert_eq!([2., 3.].map(|time| film.left(time)), [30, 40], "{style}");
    }
}

#[test]
fn schedule_follows_the_date() {
    use timing::Cue::{Begin, End};
    let mut film = schedule(&[("a", "wallclock(2000-01-01T00:00:03Z); wallclock( 2000-01-01T02:00:07.5+02:00 )", Some("wallclock(2000-01-01T00:00:05Z);a.begin+2s"), None, None),
        ("b", "wallclock(1999-12-31T23:59Z)", None, None, None), ("c", "wallclock(1999-12-31T23:59Z)", None, Some("60s"), None), ("d", "wallclock(1999-12-31T23:59Z)", None, Some("61s"), None),
        ("e", "wallclock(3s)", None, None, None), ("f", "wallclock(2000-01-01T00:00Z)+1s", None, None, None), ("g", "wallclock(2000-01-01T00:00Z", None, None, None)]);
    assert_eq!(film.upcoming().is_some(), true);
    film.advance(0., &mut || Ok(())).unwrap();
    // What has passed is running or over when the document begins.
    assert_eq!(["a", "b", "c", "d", "e", "f", "g"].iter().enumerate().filter(|(at, _)| film.live(*at)).map(|(_, id)| *id).collect::<String>(), "bd");
    assert_eq!((film.start(0), film.start(1), film.start(4), film.start(6)), (Some(3.), Some(-60.), None, None));
    film.take_log();
    assert_eq!(told(&mut film, 20.).into_iter().filter(|entry| entry.1 == 0).collect::<Vec<_>>(), [(3., 0, Begin), (5., 0, End), (7.5, 0, Begin), (9.5, 0, End)]);
}

#[test]
fn a_file_shows_what_its_date_says() {
    let bar = |begin: &str| Film::bar(&format!("<animate attributeName='x' from='0' to='80' dur='8s' fill='freeze' begin='{begin}'/>"));
    let set = |begin: &str| Film::bar(&format!("<set attributeName='x' to='40' begin='{begin}'/>"));
    assert_eq!((set("wallclock(2000-01-01)").left(0.), set("wallclock(9999-12-31)").left(0.)), (40, 0));
    // SMIL 3: what has ended before the document begins was never there.
    assert_eq!(bar("wallclock(2000-01-01)").left(0.), 0);
    // The time of the user has a zone, and both ways of writing it agree.
    assert_eq!((set("wallclock(2000-01-01T12:00)").left(0.), set("wallclock(9999-12-30T12:00)").left(0.)), (40, 0));
    // No key reaches a picture.
    let waits = bar("accessKey(a)");
    assert_eq!((waits.left(0.), waits.left(9.), waits.next()), (0, 0, None));
}

#[test]
fn keys_stand_between_other_conditions() {
    let found = |begin: &'static str, key: char| {
        let timing = timing::Timing::read(|name| (name == "begin").then_some(begin));
        assert_eq!(timing.events().map(|event| event.name).collect::<Vec<_>>(), ["click"], "{begin}");
        timing.keys(key).collect::<Vec<_>>()
    };
    for (begin, key, offsets) in [
        ("accessKey(a); click", 'a', &[0.][..]), ("click;accesskey(a) + 1s;accessKey(a)-500ms", 'a', &[1., -0.5]), ("accessKey(a); click", 'A', &[]),
        ("click; accessKey(;);accessKey(;)+2s", ';', &[0., 2.]), ("accessKey(.);click", '.', &[0.]), ("accessKey()) ; click", ')', &[0.]), ("accessKey(+)+1s;click", '+', &[1.]),
        ("accessKey( );click", ' ', &[0.]), ("accessKey(\u{e9});click", '\u{e9}', &[0.]), ("accessKey(ab);click", 'a', &[]), ("accessKey(a;click", 'a', &[]), ("accessKey(a)1s;click", 'a', &[]),
        ("ACCESSKEY(a);click", 'a', &[]), ("accessKey();click", ')', &[]),
    ] {
        assert_eq!(found(begin, key), offsets.iter().map(|offset| (*offset, false)).collect::<Vec<_>>(), "{begin}");
    }
}

#[test]
fn a_begin_is_known_through_the_elements_before_it() {
    let mut film = schedule(&[("a", "3s", None, Some("2s"), Some("3")), ("b", "a.begin+1s", None, Some("1s"), None), ("c", "b.end", None, None, None), ("d", "a.repeat(2)", None, None, None),
        ("e", "f.begin", None, None, None), ("f", "e.begin", None, None, None), ("g", "click;a.end+1s", None, None, None), ("h", "g.end", None, None, None)]);
    film.advance(0., &mut || Ok(())).unwrap();
    let starts = |film: &timing::Schedule| (0..8).map(|at| film.start(at)).collect::<Vec<_>>();
    assert_eq!(starts(&film), [Some(3.), Some(4.), Some(5.), Some(7.), None, None, Some(10.), None]);
    film.advance(4.5, &mut || Ok(())).unwrap();
    assert_eq!(starts(&film), [Some(3.), Some(4.), Some(5.), Some(7.), None, None, Some(10.), None]);
    film.advance(8.5, &mut || Ok(())).unwrap();
    // What has run is over, and what waits without an end goes on.
    assert_eq!(starts(&film), [Some(3.), None, Some(5.), Some(7.), None, None, Some(10.), None]);
}

#[test]
fn a_condition_can_come_before_the_moment_that_it_waits_for() {
    use timing::Cue::{Begin, End};
    let of = |film: &mut timing::Schedule, time: f64, at: usize| told(film, time).into_iter().filter(|entry| entry.1 == at).map(|entry| (entry.0, entry.2)).collect::<Vec<_>>();
    let first = ("a", "3s;click", None, Some("4s"), None);
    for (begin, end, time) in [("a.begin-1s", None, 2.), ("a.end-1s", None, 6.), ("a.begin-10s", None, -7.), ("b.begin-2s;a.end-2s", None, 5.), ("0s", Some("a.end-1s"), 0.)] {
        let mut film = schedule(&[first, ("b", begin, end, None, None)]);
        // Going there in small steps and at once is the same.
        let mut steps = schedule(&[first, ("b", begin, end, None, None)]);
        let mut seen = Vec::new();
        for step in 0..40 { seen.extend(of(&mut steps, f64::from(step) / 4., 1)); }
        let wanted = if end.is_some() { vec![(time, Begin), (6., End)] } else { vec![(time, Begin)] };
        assert_eq!((of(&mut film, 9.75, 1), seen), (wanted.clone(), wanted), "{begin} {end:?}");
    }
    // The next frame is at that time.
    let mut film = schedule(&[first, ("b", "a.end-1s", None, Some("500ms"), None)]);
    assert_eq!((told(&mut film, 4.), film.upcoming(), film.start(1)), (vec![(3., 0, Begin)], Some(6.), Some(6.)));
    // An end that is known to come sooner takes the begin with it.
    film.give(0, true, 5.25);
    assert_eq!(told(&mut film, 9.), [(4.25, 1, Begin), (4.75, 1, End), (5.25, 0, End)]);
    // Short intervals do not run twice.
    let mut film = schedule(&[first, ("b", "a.end-1s", None, Some("500ms"), None)]);
    assert_eq!(told(&mut film, 9.), [(3., 0, Begin), (6., 1, Begin), (6.5, 1, End), (7., 0, End)]);
}
