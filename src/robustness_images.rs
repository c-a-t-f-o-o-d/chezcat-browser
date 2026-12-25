//! The image decoders as a robustness target: every format that a page can
//! load, through both entries of the decoder.

use super::*;
use std::sync::OnceLock;

/// The project's own pictures, at least one for each format and variant.
static SEEDS: &[&[u8]] = &[
    include_bytes!("../pages/images/format-adam7-palette.png"),
    include_bytes!("../pages/images/area-pattern.png"),
    include_bytes!("../pages/images/format-rgba16.png"),
    include_bytes!("../pages/images/format-animated.apng"),
    include_bytes!("../pages/images/gif-transparent.gif"),
    include_bytes!("../pages/images/gif-interlaced.gif"),
    include_bytes!("../pages/images/gif-first-frame.gif"),
    include_bytes!("../pages/images/format-animated.gif"),
    include_bytes!("../pages/images/format-cmyk.jpg"),
    include_bytes!("../pages/images/jpeg-gray.jpg"),
    include_bytes!("../pages/images/jpeg-progressive.jpg"),
    include_bytes!("../pages/images/jpeg-oriented.jpg"),
    include_bytes!("../pages/images/format-lossy.webp"),
    include_bytes!("../pages/images/format-lossless.webp"),
    include_bytes!("../pages/images/format-animated.webp"),
    include_bytes!("../pages/images/format-rle8.bmp"),
    include_bytes!("../pages/images/format-rgb565.bmp"),
    include_bytes!("../pages/images/grid.bmp"),
    include_bytes!("../pages/images/format-icon-png.ico"),
    include_bytes!("../pages/images/format-icon.ico"),
    include_bytes!("../pages/images/format-icon.cur"),
    include_bytes!("../pages/images/format-tiled.tiff"),
    include_bytes!("../pages/images/format-pattern.qoi"),
    include_bytes!("../pages/images/format-planar.pcx"),
    include_bytes!("../pages/images/format-alpha.tga"),
    include_bytes!("../pages/images/format-alpha.pam"),
    include_bytes!("../pages/images/format-gray16.pgm"),
    include_bytes!("../pages/images/grid.ppm"),
    include_bytes!("../pages/images/format-vector.svg"),
    include_bytes!("../pages/images/svg29-clip-orbits.svg"),
    include_bytes!("../pages/images/svg29-mask-fade.svg"),
];

/// Signatures, chunk names and markers of the formats.
static TOKENS: &[&[u8]] = &[
    b"\x89PNG\r\n\x1a\n",
    b"IHDR",
    b"PLTE",
    b"tRNS",
    b"IDAT",
    b"acTL",
    b"fcTL",
    b"fdAT",
    b"IEND",
    b"GIF89a",
    b"NETSCAPE2.0",
    b"\x21\xf9\x04",
    b"\xff\xd8",
    b"\xff\xc0",
    b"\xff\xc2",
    b"\xff\xc4",
    b"\xff\xda",
    b"\xff\xdb",
    b"\xff\xdd",
    b"\xff\xd9",
    b"\xff\xe1\x00\x10Exif\x00\x00",
    b"RIFF",
    b"WEBP",
    b"VP8 ",
    b"VP8L",
    b"VP8X",
    b"ANIM",
    b"ANMF",
    b"ALPH",
    b"II*\x00",
    b"MM\x00*",
    b"BM",
    b"qoif",
    b"P7\n",
    b"<svg xmlns=\"http://www.w3.org/2000/svg\">",
    b"</svg>",
    b"<use href=\"#a\"/>",
    b"<g id=\"a\">",
    b"viewBox=\"0 0 1 1\"",
    b"<!DOCTYPE svg [<!ENTITY a \"aaaaaaaa\">]>",
    b"&a;",
];

fn decode(input: &[u8]) {
    // A page loads pictures through the first entry; icons and still
    // pictures elsewhere in the browser use the second.
    let _ = crate::image::decode_asset_checked(input, &|| Ok(()));
    let _ = crate::image::decode(input);
}

fn target(name: &'static str, parse: fn(&[u8])) -> Target {
    Target {
        name,
        seeds: SEEDS,
        tokens: TOKENS,
        longest: 64 * 1024,
        // A test build on a busy machine. The decoders themselves take
        // milliseconds for files of this size.
        time: Duration::from_secs(20),
        hang: Duration::from_secs(300),
        // The decoder keeps at most 16 megapixels of animation frames, 64 MiB,
        // beside one working picture of up to 4 megapixels.
        memory: 256 << 20,
        parse,
    }
}

/// A picture as one number: its size and every pixel (FNV-1a).
fn fingerprint(picture: &crate::image::Bitmap) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for value in [picture.width as u64, picture.height as u64].into_iter().chain(picture.pixels.iter().map(|&pixel| pixel as u64)) {
        hash = (hash ^ value).wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn seed_pictures() -> &'static Vec<u64> {
    static PICTURES: OnceLock<Vec<u64>> = OnceLock::new();
    PICTURES.get_or_init(|| {
        SEEDS
            .iter()
            .map(|seed| fingerprint(&crate::image::decode(seed).expect("every seed is a well-formed picture")))
            .collect()
    })
}

/// Planted in the test, not in the decoder: a changed file that still decodes,
/// to a picture that no seed gives, counts as a defect.
fn decode_and_refuse_new_pictures(input: &[u8]) {
    if let Ok(picture) = crate::image::decode(input) {
        assert!(seed_pictures().contains(&fingerprint(&picture)), "a new picture");
    }
}

#[test]
fn every_image_seed_is_well_formed() {
    assert_eq!(seed_pictures().len(), SEEDS.len());
    for seed in SEEDS {
        assert!(crate::image::decode_asset_checked(seed, &|| Ok(())).is_ok());
    }
}

#[test]
fn changed_image_files_do_not_break_the_decoders() {
    let target = target("images", decode);
    let count = inputs(1_500);
    let report = run(&target, seed(0x1a6e), count);
    println!("{}", report.describe());
    assert!(report.failures.is_empty(), "{}", report.describe());
    assert_eq!(report.inputs, count);
}

#[test]
fn the_image_target_reaches_pictures_that_decode() {
    // The changes are not all refused at the first check: many give a file
    // that decodes to another picture, which the planted check reports.
    let target = target("images planted picture", decode_and_refuse_new_pictures);
    let report = run(&target, 0x1a6e, 1_500);
    assert!(!report.failures.is_empty(), "{}", report.describe());
    for failure in &report.failures {
        assert!(matches!(&failure.kind, Kind::Panic(words) if words.contains("a new picture")), "{}", report.describe());
        let picture = crate::image::decode(&failure.input).unwrap();
        assert!(!seed_pictures().contains(&fingerprint(&picture)));
        std::fs::remove_file(failure.kept.as_ref().unwrap()).unwrap();
    }
}
