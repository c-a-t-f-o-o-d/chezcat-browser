use super::*;
use crate::http::image_request::ImageMarks;
use crate::http::CorsSettingsMode;

fn named(address: &str, cors: CorsSettingsMode) -> ImageKey { ImageKey { address: address.into(), cors } }

fn picture(width: usize, height: usize) -> DecodedImage {
    let text = format!("P3 {width} {height} 255 {}", "9 9 9 ".repeat(width * height));
    crate::image::decode_asset_checked(text.as_bytes(), &|| Ok(())).unwrap()
}

#[test]
fn a_file_stands_under_its_address_and_mode_until_the_document_goes() {
    let mut list = List::default();
    let (plain, open) = (named("https://a.test/a", CorsSettingsMode::NoCors), named("https://a.test/a", CorsSettingsMode::Anonymous));
    let (first, second) = (picture(1, 1), picture(2, 1));
    list.begin(3);
    list.insert(3, plain.clone(), &first);
    assert!(Arc::ptr_eq(&list.get(3, &plain).unwrap().bitmap, &first.bitmap));
    assert!(list.get(3, &open).is_none());
    // The last file under a name counts, and only once.
    let bytes = list.bytes;
    list.insert(3, plain.clone(), &first);
    assert_eq!(list.bytes, bytes);
    list.insert(3, plain.clone(), &second);
    assert!(Arc::ptr_eq(&list.get(3, &plain).unwrap().bitmap, &second.bitmap));
    // A file for another document finds no place, and that one has none of these.
    list.insert(4, open.clone(), &first);
    assert!(list.get(3, &open).is_none() && list.get(4, &open).is_none());
    list.begin(3);
    assert!(list.get(3, &plain).is_some());
    list.begin(4);
    assert!(list.get(4, &plain).is_none() && list.get(3, &plain).is_none());
    assert_eq!(list.bytes, 0);
}

#[test]
fn the_files_that_no_image_asks_for_go_first() {
    let mut list = List::default();
    // Three of these fit into the space, four do not.
    let large = picture(2048, 2048);
    let name = |number: usize| named(&format!("https://a.test/{number}"), CorsSettingsMode::NoCors);
    assert!(large.retained_bytes().unwrap() * 4 >= loader::MAX_DECODED_IMAGE_BYTES);
    for number in 0..3 { list.insert(0, name(number), &large); }
    assert!(list.get(0, &name(0)).is_some());
    list.insert(0, name(3), &large);
    assert!(list.bytes <= loader::MAX_DECODED_IMAGE_BYTES);
    assert_eq!([0, 1, 2, 3].map(|number| list.get(0, &name(number)).is_some()), [true, false, true, true]);
}

#[test]
fn a_file_is_reused_only_where_a_request_would_be_allowed() {
    let app = App::new();
    let page = navigation::address("https://a.test/page", &Location::home()).unwrap();
    let job = |policy: Option<&str>, source: &str| {
        let mut set = crate::csp::PolicySet::new(&page);
        if let Some(policy) = policy { set.add_header(policy); }
        Job {
            side: app.page_side, epoch: 0, slot: Slot::ScriptImage,
            request: DynamicImage { outside: false, available: false, marks: ImageMarks::PLAIN, node: 1, generation: 1, source: source.into(), density: 1.0, base: page.clone(), origin: page.clone(), policy: set },
            blocking: Arc::new(crate::blocking::Policy::new(&app.profile.data().settings.blocking)),
            network: app.network.clone(), cancel: Arc::new(AtomicBool::new(false)), enabled: true,
        }
    };
    let allowed = |job: &Job| key(job).map(|(key, target)| (key.address, permitted(job, &target)));
    let own = "https://a.test/i.png".to_owned();
    assert_eq!(allowed(&job(None, "/i.png")), Some((own.clone(), true)));
    assert_eq!(allowed(&job(Some("img-src 'self'"), "/i.png")), Some((own.clone(), true)));
    assert_eq!(allowed(&job(Some("img-src 'none'"), "/i.png")), Some((own.clone(), false)));
    assert_eq!(allowed(&Job { enabled: false, ..job(None, "/i.png") }), Some((own.clone(), false)));
    let rules = |rules: &[&str]| Arc::new(crate::blocking::Policy::new(&crate::blocking::Config { enabled: true, builtins: false, rules: rules.iter().map(|rule| (*rule).to_owned()).collect() }));
    for (rule, permitted) in [("a.test", false), ("b.test", true)] {
        assert_eq!(allowed(&Job { blocking: rules(&[rule]), ..job(None, "/i.png") }), Some((own.clone(), permitted)), "{rule}");
    }
    // A page of a web site has no local files.
    let local = Location { path: Some(std::path::PathBuf::from("C:/pictures/i.png")), ..Location::home() };
    assert!(!permitted(&job(None, "/i.png"), &local));
    // These have no name in the list.
    for source in ["", " ", "data:image/png,x"] { assert!(allowed(&job(None, source)).is_none(), "{source}"); }
    assert!(key(&Job { slot: Slot::Background, ..job(None, "/i.png") }).is_none());
}
