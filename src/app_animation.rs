//! Image playback is independent of scripting. Immutable composited frames are
//! shared across references; advancing a frame never parses or reflows a page.
use super::*;
use super::svg_animation::Layer;
use crate::image::Animation;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) struct Playback {
    animation: Arc<Animation>,
    started: Instant,
    frame: usize,
    deadline: Option<Instant>,
}

impl Playback {
    pub(super) fn animation(&self) -> &Arc<Animation> { &self.animation }

    pub(super) fn new(animation: Arc<Animation>, started: Instant, now: Instant) -> Self {
        let mut player = Self { animation, started, frame: 0, deadline: None };
        player.advance(now);
        player
    }

    pub(super) fn deadline(&self) -> Option<Instant> { self.deadline }

    pub(super) fn shown(&self) -> Arc<Bitmap> { self.animation.frames[self.frame].bitmap.clone() }

    pub(super) fn same(&self, other: &Self) -> bool { Arc::ptr_eq(&self.animation, &other.animation) && self.started == other.started }

    /// An SVG file, which draws its own frames, and when it began.
    pub(super) fn film(&self) -> Option<(Arc<Animation>, Instant)> {
        self.animation.film.is_some().then(|| (self.animation.clone(), self.started))
    }

    pub(super) fn advance(&mut self, now: Instant) -> bool {
        let (frame, next) = self.animation.frame_at(now.saturating_duration_since(self.started).as_millis());
        self.deadline = next.and_then(|next| self.started.checked_add(Duration::from_millis(u64::try_from(next).ok()?)));
        let changed = frame != self.frame;
        self.frame = frame;
        changed
    }
}

/// A bitmap by its number in one delivery, and its bytes. References to the
/// same bitmap have the same number, so that it counts once.
type Part = (u64, usize);

#[derive(Default)]
struct Numbering { bitmaps: HashMap<*const Bitmap, u64>, animations: HashMap<*const Animation, u64> }

impl Numbering {
    fn part(&mut self, bitmap: &Arc<Bitmap>) -> Part {
        let next = self.bitmaps.len() as u64;
        (*self.bitmaps.entry(Arc::as_ptr(bitmap)).or_insert(next), bitmap.pixels.len() * 4)
    }

    fn motion(&mut self, animation: &Arc<Animation>) -> Motion {
        let next = self.animations.len() as u64;
        Motion {
            number: *self.animations.entry(Arc::as_ptr(animation)).or_insert(next),
            frames: animation.frames.iter().map(|frame| self.part(&frame.bitmap)).collect(),
            film: animation.film.as_ref().map(|film| film.bytes()),
        }
    }
}

struct Motion {
    number: u64,
    frames: Vec<Part>,
    /// The bytes of a file that draws its own frames.
    film: Option<usize>,
}

/// What the admission of a decoded picture needs to know, without its pixels.
pub(crate) struct Measure {
    still: Part,
    motion: Option<Motion>,
    natural: Option<(usize, usize)>,
    fault: Option<String>,
}

/// How a picture enters its document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Admitted { Whole, WithoutMotion }

mod bytes {
    use super::*;
    use crate::wire::wire;
    wire!(struct Motion { number, frames, film });
    wire!(struct Measure { still, motion, natural, fault });
    wire!(enum Admitted { Whole, WithoutMotion });
    wire!(struct ImageBudget { stills, motions, natural });
}

impl Measure {
    /// The natural size of a picture that does not go into the document, if it
    /// can be kept at all.
    pub(super) fn apart(self) -> Result<Option<(usize, usize)>, String> { self.fault.map_or(Ok(self.natural), Err) }
}

impl Admitted {
    pub(super) fn apply(self, asset: &mut crate::image::DecodedImage) {
        if self == Self::WithoutMotion {
            let still = asset.animation.take().is_some_and(|animation| animation.film.as_ref().is_some_and(|film| !film.moves()));
            if still { return; }
            asset.notice = Some("Animation kept static to stay within the document's 64 MiB decoded image budget.".into());
        }
    }
}

/// The sizes of all pictures of a document, by node and whether it is a
/// background. The page admits new ones in source order.
#[derive(Default)]
pub(crate) struct ImageBudget {
    stills: HashMap<(usize, bool), Part>,
    motions: HashMap<(usize, bool), Motion>,
    natural: HashMap<usize, (usize, usize)>,
}

impl ImageBudget {
    /// The bytes of the document with this picture at its place.
    fn total(&self, place: (usize, bool), still: Part, motion: Option<&Motion>) -> Result<usize, String> {
        let motions = || self.motions.iter().filter(|(&key, _)| key != place).map(|(_, motion)| motion).chain(motion);
        let parts = self.stills.iter().filter(|(&key, _)| key != place).map(|(_, &part)| part)
            .chain([still]).chain(motions().flat_map(|motion| motion.frames.iter().copied()));
        let mut seen = HashSet::new();
        let mut bytes = 0usize;
        for (number, size) in parts {
            seen.try_reserve(1).map_err(|_| "Cannot reserve document image accounting.")?;
            if seen.insert(number) { bytes = bytes.checked_add(size).ok_or("Image byte count overflow.")?; }
        }
        seen.clear();
        for (number, size) in motions().filter_map(|motion| Some((motion.number, motion.film?))) {
            if seen.insert(number) { bytes = bytes.checked_add(size).ok_or("Image byte count overflow.")?; }
        }
        Ok(bytes)
    }

    pub(super) fn admit(&mut self, node: usize, background: bool, measure: Measure) -> Result<Admitted, String> {
        let Measure { still, mut motion, natural, fault } = measure;
        if let Some(fault) = fault { return Err(fault); }
        let place = (node, background);
        let mut admitted = Admitted::Whole;
        let mut total = self.total(place, still, motion.as_ref())?;
        if total > loader::MAX_DECODED_IMAGE_BYTES && motion.take().is_some() {
            admitted = Admitted::WithoutMotion;
            total = self.total(place, still, None)?;
        }
        if total > loader::MAX_DECODED_IMAGE_BYTES { return Err("Decoded image budget exceeded (64 MiB).".into()); }
        self.stills.insert(place, still);
        match motion {
            Some(motion) => self.motions.insert(place, motion),
            None => self.motions.remove(&place),
        };
        if let Some(natural) = natural { self.natural.insert(node, natural); }
        Ok(admitted)
    }

    pub(super) fn remove(&mut self, node: usize) {
        self.stills.remove(&(node, false));
        self.motions.remove(&(node, false));
        self.natural.remove(&node);
    }

    pub(super) fn natural_size(&self, node: usize) -> Option<(usize, usize)> { self.natural.get(&node).copied() }
}

impl App {
    /// The sizes of what the document has and of new pictures, which have the
    /// density that their elements chose.
    pub(super) fn image_sizes<'a>(
        &self, new: impl IntoIterator<Item = (usize, &'a crate::image::DecodedImage)>, densities: &HashMap<usize, f64>,
    ) -> (ImageBudget, HashMap<usize, Measure>) {
        let mut numbers = Numbering::default();
        let stills = self.images.iter().map(|(&node, bitmap)| ((node, false), bitmap))
            .chain(self.backgrounds.iter().map(|(&node, bitmap)| ((node, true), bitmap)))
            .map(|(place, bitmap)| (place, numbers.part(bitmap))).collect();
        let motions = self.retained_animations().map(|(place, animation)| (place, numbers.motion(animation))).collect();
        let new = new.into_iter().map(|(node, asset)| (node, Measure {
            still: numbers.part(&asset.bitmap),
            motion: asset.animation.as_ref().map(|animation| numbers.motion(animation)),
            natural: super::natural_image_sizes(&HashMap::from([(node, asset.bitmap.clone())]), densities).remove(&node)
                .map(|size| asset.animation.as_ref().map_or(size, |animation| animation.natural(size))),
            fault: asset.retained_bytes().err(),
        })).collect();
        let natural = self.picture_sizes(&HashMap::new());
        (ImageBudget { stills, motions, natural }, new)
    }

    /// The natural sizes of the pictures that take part in the layout: those of
    /// elements, and those that style sheets put into boxes.
    pub(super) fn picture_sizes(&self, drawings: &HashMap<usize, super::inline_svg::Source>) -> HashMap<usize, (usize, usize)> {
        let mut sizes = super::inline_svg::page_sizes(&self.images, &self.image_densities, drawings, &self.animations);
        for (&number, bitmap) in self.backgrounds.iter().filter(|(&number, _)| crate::css::generated_content::shown(number)) {
            let size = (bitmap.width, bitmap.height);
            sizes.insert(number, self.background_animations.get(&number).map_or(size, |(animation, _)| animation.natural(size)));
        }
        sizes
    }

    fn fit_picture(&self, node: usize, background: bool, density: f64, asset: &mut crate::image::DecodedImage) -> Result<(), String> {
        let (mut budget, mut new) = self.image_sizes([(node, &*asset)], &HashMap::from([(node, density)]));
        let measure = new.remove(&node).expect("the picture was measured");
        budget.admit(node, background, measure)?.apply(asset);
        Ok(())
    }

    fn retained_animations(&self) -> impl Iterator<Item = ((usize, bool), &Arc<Animation>)> {
        self.animations.iter().map(|(&node, player)| ((node, false), &player.animation))
            .chain(self.background_animations.iter().filter(|(node, _)| self.backgrounds.contains_key(node))
                .map(|(&node, (animation, _))| ((node, true), animation)))
    }

    /// Fit a picture of the parser, for which the loader has chosen a density.
    pub(super) fn fit_document_image(&self, node: usize, asset: &mut crate::image::DecodedImage) -> Result<(), String> {
        self.fit_chosen_image(node, self.image_densities.get(&node).copied().unwrap_or(1.0), asset)
    }

    pub(super) fn fit_chosen_image(&self, node: usize, density: f64, asset: &mut crate::image::DecodedImage) -> Result<(), String> {
        self.fit_picture(node, false, density, asset)
    }

    pub(super) fn fit_document_background(&self, node: usize, asset: &mut crate::image::DecodedImage) -> Result<(), String> {
        self.fit_picture(node, true, 1.0, asset)
    }

    /// A reused resource has one time origin, even if references arrive
    /// in separate background-loader deliveries.
    pub(super) fn animation_start(&self, animation: &Arc<Animation>, now: Instant) -> Instant {
        self.animations.values().map(|player| (&player.animation, player.started))
            .chain(self.background_animations.values().map(|(animation, started)| (animation, *started)))
            .find(|(other, _)| Arc::ptr_eq(animation, other)).map_or(now, |(_, started)| started)
    }

    pub(super) fn install_animations(&mut self, animations: HashMap<usize, Arc<Animation>>) {
        let now = Instant::now();
        for (node, animation) in animations {
            if animation.frames.is_empty() {
                continue;
            }
            let started = self.animation_start(&animation, now);
            let player = Playback::new(animation, started, now);
            self.images
                .insert(node, player.animation.frames[player.frame].bitmap.clone());
            self.animations.insert(node, player);
        }
    }

    fn visible_animated_nodes(&self) -> Vec<usize> {
        // Most pages have no picture with another frame.
        if self.animations.values().all(|player| player.deadline.is_none()) {
            return Vec::new();
        }
        self.visible_pictures(|(node, layer)| layer == Layer::Image && self.animations.contains_key(&node))
            .into_keys().map(|(node, _)| node).collect()
    }

    pub(super) fn next_image_frame(&self) -> Option<Instant> {
        self.visible_animated_nodes()
            .iter()
            .filter_map(|node| self.animations[node].deadline)
            .chain(self.next_svg_frame())
            .chain(self.native_motion_due())
            .min()
    }

    fn poll_image_frames_at(&mut self, now: Instant) -> bool {
        let visible = self.visible_animated_nodes();
        let mut changed = self.poll_svg_motions(now);
        for node in visible {
            let player = self.animations.get_mut(&node).unwrap();
            if player.deadline.is_some_and(|due| due <= now) && player.advance(now) {
                self.images
                    .insert(node, player.animation.frames[player.frame].bitmap.clone());
                self.native_picture_changed(node, now);
                changed = true;
            }
        }
        self.poll_native_motion(now);
        changed
    }

    pub fn next_page_timer(&self) -> Option<Instant> {
        self.next_script_timer()
            .into_iter()
            .chain(self.smooth_root_scroll.map(|scroll| scroll.next_tick))
            .chain(self.next_image_frame())
            .chain(self.next_media_timer())
            .chain(self.next_audio_timer())
            .chain(self.next_font_timer())
            .min()
    }

    pub fn poll_page_timer(&mut self) -> bool {
        let pause_changed=if self.scripting.as_ref().is_some_and(|p|p.has_media_tasks()) {self.flush_embedded_video()} else {false};
        let scripts = self
            .next_script_timer()
            .is_some_and(|due| due <= Instant::now())
            && self.poll_script_timer();
        let images = self.poll_image_frames_at(Instant::now());
        let media=self.poll_media_timer_at(Instant::now());
        let audio=self.poll_audio_timer_at(Instant::now());
        let fonts = self.poll_font_timer_at(Instant::now());
        let pending_scroll = self.apply_script_scroll();
        let smooth_scroll = self.poll_smooth_root_scroll(Instant::now());
        pending_scroll || smooth_scroll || pause_changed || scripts || images || media || audio || fonts
    }

    fn poll_smooth_root_scroll(&mut self, now: Instant) -> bool {
        let Some(mut scroll) = self.smooth_root_scroll else { return false; };
        if now < scroll.next_tick { return false; }
        self.smooth_root_scroll = None;
        let elapsed = now.saturating_duration_since(scroll.started).as_millis().min(300) as i64;
        // Cubic ease-out reaches the exact measured target in a bounded 300 ms.
        let remaining = 300 - elapsed;
        let fraction = 300_i64.pow(3) - remaining.pow(3);
        let denominator = 300_i64.pow(3);
        let step = |from: i32, to: i32| {
            (i64::from(from) + i64::from(to - from) * fraction / denominator) as i32
        };
        self.set_scroll_x(step(scroll.from_x, scroll.to_x));
        self.set_scroll(step(scroll.from_y, scroll.to_y));
        if elapsed == 300 {
            self.smooth_root_scroll = None;
        } else {
            scroll.next_tick = now + std::time::Duration::from_millis(16);
            self.smooth_root_scroll = Some(scroll);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::ImageFrame;

    fn sequence(plays: Option<u32>) -> Arc<Animation> {
        Arc::new(Animation {
            film: None,
            frames: [0xffff0000, 0xff00ff00, 0xff0000ff]
                .into_iter()
                .zip([10, 30, 40])
                .map(|(pixel, delay_ms)| ImageFrame {
                    bitmap: Arc::new(Bitmap {
                        width: 1,
                        height: 1,
                        pixels: vec![pixel],
                    }),
                    delay_ms,
                })
                .collect(),
            plays,
        })
    }

    #[test]
    fn absolute_clock_obeys_delays_loops_and_final_frame_without_catchup_work() {
        let start = Instant::now();
        let mut player = Playback::new(sequence(Some(2)), start, start);
        assert_eq!(player.frame, 0);
        assert_eq!(player.deadline, Some(start + Duration::from_millis(20)));
        assert!(!player.advance(start + Duration::from_millis(19)));
        assert!(player.advance(start + Duration::from_millis(20)));
        assert_eq!(player.frame, 1);
        assert!(player.advance(start + Duration::from_millis(90)));
        assert_eq!(player.frame, 0);
        assert!(player.advance(start + Duration::from_secs(86400)));
        assert_eq!(player.frame, 2);
        assert!(player.deadline.is_none());

        let mut repeating = Playback::new(sequence(None), start, start);
        let far = start + Duration::from_millis(90_000_050);
        repeating.advance(far);
        assert_eq!(repeating.frame, 2);
        assert_eq!(repeating.deadline, Some(far + Duration::from_millis(40)));
    }

    #[test]
    fn real_gif_apng_and_webp_documents_play_without_javascript_and_clear_on_navigation() {
        for name in [
            "format-animated.gif",
            "format-animated.apng",
            "format-animated.webp",
        ] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("pages/images")
                .join(name);
            let mut app = App::new();
            app.scripts_enabled = false;
            app.open(&path);
            assert_eq!(app.animations.len(), 1, "{name}: {:?}", app.events);
            let node = *app.animations.keys().next().unwrap();
            let player = &app.animations[&node];
            let first = app.images[&node].clone();
            let second = player.animation.frames[1].bitmap.clone();
            let due = player.started + Duration::from_millis(player.animation.frame_at(0).1.unwrap() as u64);
            let layout = app.page.items.as_ptr();
            assert!(app.next_script_timer().is_none());
            assert!(app.poll_image_frames_at(due));
            assert!(Arc::ptr_eq(&app.images[&node], &second));
            assert!(!Arc::ptr_eq(&first, &second));
            assert_eq!(layout, app.page.items.as_ptr());
            app.open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("pages/second.html"));
            assert!(app.animations.is_empty());
            assert!(app.next_image_frame().is_none());
        }
    }

    #[test]
    fn real_reused_animation_waits_offscreen_and_restarts_when_resize_reveals_it() {
        let path =
            std::env::temp_dir().join(format!("chezcat-animation-page-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(path.clone());
        std::fs::write(
            path.join("motion.gif"),
            include_bytes!("../pages/images/format-animated.gif"),
        )
        .unwrap();
        std::fs::write(path.join("index.html"),"<body style='margin:0'><div style='height:600px'>Scroll down</div><img src=motion.gif width=160 height=96><img src=motion.gif width=160 height=96></body>").unwrap();
        let mut app = App::new();
        app.scripts_enabled = false;
        app.resize(800, 400);
        app.open(&path.join("index.html"));
        assert_eq!(app.animations.len(), 2);
        let players: Vec<_> = app.animations.values().collect();
        assert!(Arc::ptr_eq(&players[0].animation, &players[1].animation));
        assert_eq!(players[0].started, players[1].started);
        let start = players[0].started;
        assert!(app.next_page_timer().is_none());
        app.resize(800, 1000);
        assert!(app.next_page_timer().is_some());
        assert!(app.poll_image_frames_at(start + Duration::from_millis(150)));
        let frames: Vec<_> = app.images.values().collect();
        assert!(Arc::ptr_eq(frames[0], frames[1]));
        app.set_images_enabled(false);
        assert!(app.animations.is_empty() && app.next_image_frame().is_none());
    }

    #[test]
    fn image_animation_runs_with_scripts_off_and_never_reflows_or_edits_forms() {
        let mut app = App::new();
        app.scripts_enabled = false;
        app.document = html::parse("<body><img id=a width=20 height=20><img id=b width=20 height=20><input id=entry value=kept></body>");
        app.forms = Forms::new(&app.document);
        let ids: Vec<_> = app
            .document
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(n, _)| {
                app.document
                    .attr(n, "id")
                    .filter(|id| *id == "a" || *id == "b")
                    .map(|_| n)
            })
            .collect();
        let frames = sequence(Some(2));
        app.install_animations(HashMap::from([(ids[0], frames.clone())]));
        app.install_animations(HashMap::from([(ids[1], frames)]));
        app.reflow();
        let start = app.animations[&ids[0]].started;
        assert_eq!(app.animations[&ids[1]].started, start);
        let layout = app.page.items.as_ptr();
        assert!(app.next_script_timer().is_none());
        assert!(app.next_page_timer().is_some());
        assert!(app.poll_image_frames_at(start + Duration::from_millis(25)));
        assert_eq!(app.images[&ids[0]].pixels, [0xff00ff00]);
        assert!(Arc::ptr_eq(&app.images[&ids[0]], &app.images[&ids[1]]));
        assert_eq!(app.page.items.as_ptr(), layout);
        assert!(app
            .forms
            .controls
            .values()
            .any(|c| c.value.text() == "kept"));
        app.view = View::Resources;
        assert!(app.next_page_timer().is_none());
        assert!(!app.poll_image_frames_at(start + Duration::from_millis(80)));
        app.view = View::Page;
        assert!(app.poll_image_frames_at(start + Duration::from_millis(180)));
        assert_eq!(app.images[&ids[0]].pixels, [0xff0000ff]);
        assert!(app.next_image_frame().is_none());
    }
}
