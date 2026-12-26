use super::*;
use std::time::Duration;
use std::sync::atomic::{AtomicU64, Ordering};

fn fields(value: &str) -> Vec<(String, String)> {
    vec![("Strict-Transport-Security".into(), value.into())]
}

#[test]
fn accepts_ordered_and_quoted_directives_without_trusting_unknown_text() {
    assert_eq!(
        parse_field("includeSubDomains; Max-Age=\"1\\2\"; extension=\"a;b\""),
        Some(Directive { max_age: "12".into(), include_subdomains: true })
    );
    assert_eq!(
        parse_field("max-age=0"),
        Some(Directive { max_age: "0".into(), include_subdomains: false })
    );
    assert_eq!(
        parse_field("MAX-AGE=18446744073709551615; unknown=token"),
        Some(Directive { max_age: u64::MAX.to_string(), include_subdomains: false })
    );
    assert_eq!(parse_field("max-age=000184467440737095516160000"),
        Some(Directive { max_age: "184467440737095516160000".into(), include_subdomains: false }));
}

#[test]
fn rejects_ambiguous_or_malformed_fields_as_a_whole() {
    for field in [
        "",
        "includeSubDomains",
        "max-age=-1",
        "max-age=1; max-AGE=2",
        "max-age=1; includeSubDomains=value",
        "max-age=1; extension=\"unterminated",
        "max-age=1; extension=\"bad\rvalue\"",
        "max-age=\"1 2\"",
        "max-age=1; ; extension=ok",
        "max-age=1; extension=two words",
    ] {
        assert_eq!(parse_field(field), None, "{field:?}");
    }
}

#[test]
fn host_matching_uses_labels_and_excludes_ip_literals() {
    assert_eq!(domain("EXAMPLE.test."), Some("example.test".into()));
    assert_eq!(domain("127.0.0.1"), None);
    assert_eq!(domain("::1"), None);
    assert_eq!(domain("example.test.."), None);
    assert!(governs("example.test", false, "example.test"));
    assert!(!governs("example.test", false, "a.example.test"));
    assert!(governs("example.test", true, "a.example.test"));
    assert!(!governs("example.test", true, "badexample.test"));
    assert!(!governs("example.test", true, "example.test.evil"));
}

#[test]
fn upgrades_transport_scheme_and_port_without_changing_request_target() {
    let plain = crate::url::parse("http://example.test/path?q=1").unwrap().0;
    let upgraded = upgrade(&plain);
    assert_eq!(upgraded.display(), "https://example.test/path?q=1");
    let custom = crate::url::parse("http://example.test:8080/path").unwrap().0;
    assert_eq!(upgrade(&custom).display(), "https://example.test:8080/path");
    let secure = crate::url::parse("https://example.test:8443/path").unwrap().0;
    assert_eq!(upgrade(&secure), secure);
}

#[test]
fn first_authenticated_field_controls_host_only_and_ancestor_lifetimes() {
    let store = Store::memory();
    let wall = UNIX_EPOCH + Duration::from_secs(1_000_000);
    let steady = Instant::now();
    let parent = crate::url::parse("https://example.test/").unwrap().0;
    let child = crate::url::parse("https://child.example.test/").unwrap().0;
    let plain_child = crate::url::parse("http://child.example.test/path").unwrap().0;
    assert!(!store.observe(&plain_child, &fields("max-age=10"), wall, steady).unwrap());
    assert_eq!(store.transport_url(&plain_child, wall, steady).unwrap(), plain_child);
    store.observe(&parent, &fields("max-age=10; includeSubDomains"), wall, steady).unwrap();
    store.observe(&child, &fields("max-age=4"), wall, steady).unwrap();
    assert!(store.transport_url(&plain_child, wall, steady).unwrap().secure);
    store.observe(&child, &fields("max-age=0"), wall, steady).unwrap();
    assert!(store.transport_url(&plain_child, wall, steady).unwrap().secure);
    let duplicate = vec![
        ("Strict-Transport-Security".into(), "max-age=0".into()),
        ("Strict-Transport-Security".into(), "max-age=100".into()),
    ];
    store.observe(&parent, &duplicate, wall, steady).unwrap();
    assert_eq!(store.transport_url(&plain_child, wall, steady).unwrap(), plain_child);
}

#[test]
fn steady_elapsed_and_forward_wall_clock_expire_without_backward_extension() {
    let store = Store::memory();
    let wall = UNIX_EPOCH + Duration::from_secs(1_000_000);
    let steady = Instant::now();
    let secure = crate::url::parse("https://example.test/").unwrap().0;
    let plain = crate::url::parse("http://example.test/").unwrap().0;
    store.observe(&secure, &fields("max-age=10"), wall, steady).unwrap();
    assert!(store.transport_url(&plain, wall - Duration::from_secs(20), steady + Duration::from_secs(9)).unwrap().secure);
    assert_eq!(store.transport_url(&plain, wall, steady + Duration::from_secs(10)).unwrap(), plain);
    store.observe(&secure, &fields("max-age=10"), wall, steady).unwrap();
    assert_eq!(store.transport_url(&plain, wall + Duration::from_secs(10), steady).unwrap(), plain);
}

#[test]
fn huge_finite_lifetime_keeps_decimal_precision_and_expires_at_boundary() {
    assert_eq!(decimal_add_u64("999999999999999999999999999999", 2),
        "1000000000000000000000000000001");
    assert_eq!(decimal_sub_u64("1000000000000000000000000000001", 2),
        Some("999999999999999999999999999999".into()));
    let store = Store::memory();
    let wall = UNIX_EPOCH + Duration::from_secs(1_000_000);
    let steady = Instant::now();
    let secure = crate::url::parse("https://example.test/").unwrap().0;
    let plain = crate::url::parse("http://example.test/").unwrap().0;
    let age = "999999999999999999999999999999";
    store.observe(&secure, &fields(&format!("max-age={age}")), wall, steady).unwrap();
    assert!(store.transport_url(&plain, wall + Duration::from_secs(1), steady + Duration::from_secs(1)).unwrap().secure);
    assert_eq!(decimal_sub_u64(age, 1), Some("999999999999999999999999999998".into()));
}

struct Fixture(std::path::PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!("chezcat-hsts-{}-{}",
            std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn file(&self) -> PathBuf { self.0.join("transport-security.txt") }
}
impl Drop for Fixture {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

#[cfg(windows)]
#[test]
fn hsts_snapshot_does_not_follow_replaced_ancestor_directory() {
    use std::cell::Cell;
    use std::os::windows::fs::symlink_dir;
    let fixture = Fixture::new();
    let site = fixture.0.join("site");
    let private = fixture.0.join("private");
    fs::create_dir(&site).unwrap();
    fs::create_dir(&private).unwrap();
    let selected = site.join("transport-security.txt");
    let alternate = private.join("transport-security.txt");
    let store = Store::open(selected.clone()).unwrap();
    let secure = crate::url::parse("https://example.test/").unwrap().0;
    store.observe(&secure, &fields("max-age=3600"), SystemTime::now(), Instant::now()).unwrap();
    let selected_bytes = read_snapshot(&selected).unwrap().unwrap();
    let alternate_bytes = encode_store(
        &BTreeMap::new(), 1, 0, wall_time(SystemTime::now()).unwrap(), Instant::now()
    ).unwrap();
    let (_, _, empty) = decode_store(&alternate_bytes,
        wall_time(SystemTime::now()).unwrap(), Instant::now()).unwrap();
    assert!(empty.is_empty());
    assert_ne!(selected_bytes, alternate_bytes);
    fs::write(&alternate, &alternate_bytes).unwrap();
    let swapped = Cell::new(false);
    let loaded = read_snapshot_after_check(&selected, || {
        fs::remove_file(&selected).unwrap();
        fs::remove_dir(&site).unwrap();
        match symlink_dir(&private, &site) {
            Ok(()) => swapped.set(true),
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied
                || error.raw_os_error() == Some(1314) => {},
            Err(error) => panic!("Cannot create HSTS ancestor symlink fixture: {error}"),
        }
    });
    if !swapped.get() { return; }
    assert!(matches!(loaded, Err(ref error) if error.contains("opened transport-security store path changed")),
        "HSTS reader accepted an alternate empty transport policy after ancestor replacement: {loaded:?}");
}

#[cfg(windows)]
#[test]
fn hsts_writer_does_not_follow_replaced_ancestor_directory() {
    use std::cell::Cell;
    use std::os::windows::fs::symlink_dir;
    let fixture = Fixture::new();
    let site = fixture.0.join("site");
    let private = fixture.0.join("private");
    let moved = fixture.0.join("moved-site");
    fs::create_dir(&site).unwrap();
    fs::create_dir(&private).unwrap();
    let selected = site.join("transport-security.txt");
    let alternate = private.join("transport-security.txt");
    let store = Store::open(selected.clone()).unwrap();
    let secure = crate::url::parse("https://example.test/").unwrap().0;
    store.observe(&secure, &fields("max-age=3600"), SystemTime::now(), Instant::now()).unwrap();
    drop(store);
    let original = read_snapshot(&selected).unwrap().unwrap();
    fs::write(&alternate, &original).unwrap();
    let wall = wall_time(SystemTime::now()).unwrap();
    let steady = Instant::now();
    let (generation, clear_epoch, entries) = decode_store(&original, wall, steady).unwrap();
    let mut durable = Durable { path: selected.clone(), original: Some(original.clone()), generation };
    let swapped = Cell::new(false);
    let result = commit_store_after_check(&mut durable, &entries, clear_epoch, wall, steady, || {
        fs::rename(&site, &moved).unwrap();
        match symlink_dir(&private, &site) {
            Ok(()) => swapped.set(true),
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied
                || error.raw_os_error() == Some(1314) => {},
            Err(error) => panic!("Cannot create HSTS writer ancestor symlink fixture: {error}"),
        }
    });
    if !swapped.get() { return; }
    assert!(matches!(result, Err(ref error) if error.contains("opened HSTS writer parent changed")),
        "HSTS writer accepted a redirected parent directory: {result:?}");
    assert_eq!(fs::read(moved.join("transport-security.txt")).unwrap(), original);
    assert_eq!(fs::read(&alternate).unwrap(), original);
}

#[cfg(windows)]
#[test]
fn hsts_replaced_lock_is_not_deleted_by_writer_cleanup() {
    let fixture = Fixture::new();
    let path = sibling(&fixture.file(), ".lock");
    let lock = create_owned_sidecar_file(&path).unwrap();
    let guard = OwnedPath { path: path.clone(), file: Some(lock), installed: false };
    let moved = fixture.0.join("moved-owned-lock");
    fs::rename(&path, &moved).unwrap();
    fs::write(&path, b"unrelated lock").unwrap();
    drop(guard);
    assert!(!moved.exists(), "owned HSTS sidecar survived cleanup");
    assert_eq!(fs::read(&path).unwrap(), b"unrelated lock",
        "HSTS lock cleanup removed another file");
}

#[cfg(windows)]
#[test]
fn hsts_stage_substitution_cannot_publish_foreign_policy() {
    let fixture = Fixture::new();
    let selected = fixture.file();
    let store = Store::open(selected.clone()).unwrap();
    let secure = crate::url::parse("https://example.test/").unwrap().0;
    store.observe(&secure, &fields("max-age=3600"), SystemTime::now(), Instant::now()).unwrap();
    drop(store);
    let original = read_snapshot(&selected).unwrap().unwrap();
    let wall = wall_time(SystemTime::now()).unwrap();
    let steady = Instant::now();
    let (generation, clear_epoch, entries) = decode_store(&original, wall, steady).unwrap();
    let mut durable = Durable { path: selected.clone(), original: Some(original), generation };
    let stage = std::cell::RefCell::new(None);
    commit_store_after_stage(&mut durable, &entries, clear_epoch, wall, steady, || {}, || {
        let path = fs::read_dir(&fixture.0).unwrap().map(|entry| entry.unwrap().path())
            .find(|path| path.file_name().unwrap().to_string_lossy().starts_with("transport-security.txt.tmp-"))
            .unwrap();
        let moved = fixture.0.join("moved-owned-stage");
        fs::rename(&path, &moved).unwrap();
        fs::write(&path, b"foreign policy").unwrap();
        *stage.borrow_mut() = Some(path);
    }).unwrap();
    assert_eq!(fs::read(stage.into_inner().unwrap()).unwrap(), b"foreign policy");
    let committed = read_snapshot(&selected).unwrap().unwrap();
    let (actual_generation, _, actual_entries) = decode_store(&committed, wall, steady).unwrap();
    assert_eq!(actual_generation, generation + 1);
    assert_eq!(actual_entries.len(), entries.len());
    assert_eq!(durable.original, Some(committed));
}

#[cfg(windows)]
#[test]
fn hsts_replaced_stage_is_not_deleted_by_failed_cleanup() {
    let fixture = Fixture::new();
    let path = sibling(&fixture.file(), ".tmp-test");
    let stage = create_owned_sidecar_file(&path).unwrap();
    let guard = OwnedPath { path: path.clone(), file: Some(stage), installed: false };
    let moved = fixture.0.join("moved-owned-stage");
    fs::rename(&path, &moved).unwrap();
    fs::write(&path, b"unrelated stage").unwrap();
    drop(guard);
    assert!(!moved.exists(), "owned HSTS sidecar survived cleanup");
    assert_eq!(fs::read(&path).unwrap(), b"unrelated stage",
        "HSTS stage cleanup removed another file");
}

#[test]
fn durable_store_distinguishes_absence_from_unknown_or_corrupt_state() {
    let fixture = Fixture::new();
    let file = fixture.file();
    let store = Store::open(file.clone()).unwrap();
    assert!(!file.exists());
    let wall = SystemTime::now();
    let steady = Instant::now();
    let secure = crate::url::parse("https://example.test/").unwrap().0;
    let plain = crate::url::parse("http://a.example.test/").unwrap().0;
    store.observe(&secure, &fields("max-age=3600; includeSubDomains"), wall, steady).unwrap();
    let committed = fs::read(&file).unwrap();
    assert!(committed.starts_with(b"ChezCat HSTS 1\n"));
    assert!(Store::open(file.clone()).unwrap().transport_url(&plain, SystemTime::now(), Instant::now()).unwrap().secure);
    let unknown_prefix = b"ChezCat HSTS 999\ngeneration\t1\nclear_epoch\t0\n";
    fs::write(&file, format!("{}sha256\t{}\n",
        std::str::from_utf8(unknown_prefix).unwrap(),
        hex(&crate::crypto_hash::sha256(unknown_prefix)))).unwrap();
    assert!(Store::open(file.clone()).err().unwrap().contains("version"));
    let unavailable = Store::unavailable("unknown version".into());
    assert!(unavailable.transport_url(&plain, wall, steady).is_err());
    fs::write(&file, committed.clone()).unwrap();
    let mut corrupt = committed;
    let at = corrupt.windows(12).position(|part| part == b"example.test").unwrap();
    corrupt[at] = b'X';
    fs::write(&file, corrupt).unwrap();
    assert!(Store::open(file).err().unwrap().contains("integrity"));
}

#[test]
fn durable_store_rejects_duplicate_host_even_when_first_record_expired() {
    let steady = Instant::now();
    let wall = Duration::from_secs(1_000_000);
    let mut entries = BTreeMap::new();
    entries.insert("example.test".into(), Entry {
        deadline_seconds: "1000100".into(), deadline_nanos: 0,
        remaining: Lifetime { seconds: "100".into(), nanos: 0 },
        epoch: steady, include_subdomains: false,
    });
    let encoded = encode_store(&entries, 1, 0, wall, steady).unwrap();
    let text = std::str::from_utf8(&encoded).unwrap();
    let record = text.lines().find(|line| line.starts_with("record\t")).unwrap();
    let prefix = text.split("sha256\t").next().unwrap();
    let duplicated = format!("{prefix}{record}\n");
    let bytes = format!("{duplicated}sha256\t{}\n",
        hex(&crate::crypto_hash::sha256(duplicated.as_bytes())));
    assert!(decode_store(bytes.as_bytes(), wall + Duration::from_secs(100), steady).is_err());
}

#[test]
fn failed_durable_mutation_preserves_bytes_and_blocks_uncertain_http() {
    let fixture = Fixture::new();
    let file = fixture.file();
    let store = Store::open(file.clone()).unwrap();
    let wall = SystemTime::now();
    let steady = Instant::now();
    let secure = crate::url::parse("https://example.test/").unwrap().0;
    let plain = crate::url::parse("http://example.test/").unwrap().0;
    store.observe(&secure, &fields("max-age=3600"), wall, steady).unwrap();
    let before = fs::read(&file).unwrap();
    let lock_path = sibling(&file, ".lock");
    fs::write(&lock_path, b"other writer").unwrap();
    assert!(store.observe(&secure, &fields("max-age=7200"), SystemTime::now(), Instant::now()).is_err());
    assert_eq!(fs::read(&file).unwrap(), before);
    assert!(store.transport_url(&plain, SystemTime::now(), Instant::now()).is_err());
    assert_eq!(fs::read(&lock_path).unwrap(), b"other writer");
}

#[test]
fn persisted_remaining_bound_never_restarts_at_original_max_age() {
    let wall = Duration::from_secs(1_000_000);
    let steady = Instant::now();
    let mut entries = BTreeMap::new();
    entries.insert("example.test".into(), Entry {
        deadline_seconds: "1000100".into(), deadline_nanos: 0,
        remaining: Lifetime { seconds: "20".into(), nanos: 0 },
        epoch: steady, include_subdomains: false,
    });
    let bytes = encode_store(&entries, 7, 3, wall, steady).unwrap();
    let (_, clear_epoch, recovered) = decode_store(&bytes, wall + Duration::from_secs(10), steady).unwrap();
    assert_eq!(clear_epoch, 3);
    let entry = recovered.get("example.test").unwrap();
    assert_eq!(entry.remaining.seconds, "20");
    let (_, _, recovered) = decode_store(&bytes, wall + Duration::from_secs(95), steady).unwrap();
    assert_eq!(recovered.get("example.test").unwrap().remaining.seconds, "5");
    let (_, _, recovered) = decode_store(&bytes, wall + Duration::from_secs(100), steady).unwrap();
    assert!(recovered.is_empty());
}

#[test]
fn clear_generation_rejects_old_inflight_response_and_survives_restart() {
    let fixture = Fixture::new();
    let file = fixture.file();
    let store = Store::open(file.clone()).unwrap();
    let secure = crate::url::parse("https://example.test/").unwrap().0;
    let plain = crate::url::parse("http://example.test/").unwrap().0;
    let old = store.clear_generation();
    let wall = SystemTime::now();
    let steady = Instant::now();
    store.observe_at_generation(&secure, &fields("max-age=3600"), wall, steady, old).unwrap();
    assert!(store.transport_url(&plain, SystemTime::now(), Instant::now()).unwrap().secure);
    store.clear_all(SystemTime::now(), Instant::now()).unwrap();
    assert_eq!(store.clear_generation(), old + 1);
    assert!(!store.observe_at_generation(&secure, &fields("max-age=3600"),
        SystemTime::now(), Instant::now(), old).unwrap());
    assert_eq!(store.transport_url(&plain, SystemTime::now(), Instant::now()).unwrap(), plain);
    let reopened = Store::open(file).unwrap();
    assert_eq!(reopened.clear_generation(), old + 1);
    assert_eq!(reopened.transport_url(&plain, SystemTime::now(), Instant::now()).unwrap(), plain);
}

#[test]
fn second_process_holds_a_transport_security_save() {
    let Some(selected) = crate::profile::abandoned_save_files::tests::held_target() else { return };
    let original = read_snapshot(&selected).unwrap().unwrap();
    let wall = wall_time(SystemTime::now()).unwrap();
    let steady = Instant::now();
    let (generation, clear_epoch, entries) = decode_store(&original, wall, steady).unwrap();
    let mut durable = Durable { path: selected, original: Some(original), generation };
    let _ = commit_store_after_stage(&mut durable, &entries, clear_epoch, wall, steady, || {}, || crate::profile::abandoned_save_files::tests::hold());
}

#[cfg(windows)]
#[test]
fn a_transport_security_save_cut_short_by_an_abnormal_exit_is_recovered() {
    use crate::profile::abandoned_save_files::tests::{names_with, Holder};
    let fixture = Fixture::new();
    let file = fixture.file();
    let first = crate::url::parse("https://first.test/").unwrap().0;
    let second = crate::url::parse("https://second.test/").unwrap().0;
    let plain = crate::url::parse("http://second.test/").unwrap().0;
    Store::open(file.clone()).unwrap()
        .observe(&first, &fields("max-age=3600"), SystemTime::now(), Instant::now()).unwrap();
    let committed = fs::read(&file).unwrap();
    let lock = sibling(&file, ".lock");

    let holder = Holder::start("http::hsts::tests::second_process_holds_a_transport_security_save", &file);
    assert!(lock.exists());
    assert_eq!(names_with(&fixture.0, ".tmp-").len(), 1);
    // A running browser keeps its lock and its staged file. Opening the
    // store writes a checkpoint, so it is refused for as long as they are held.
    assert!(Store::open(file.clone()).err().unwrap().contains("Cannot lock the transport-security store"));
    assert!(lock.exists());
    assert_eq!(names_with(&fixture.0, ".tmp-").len(), 1);

    holder.end_abnormally();
    assert!(lock.exists(), "the ended process left its lock");
    assert_eq!(names_with(&fixture.0, ".tmp-").len(), 1, "the ended process left its staged file");
    assert_eq!(fs::read(&file).unwrap(), committed);

    // The next start records and applies policy with no help from the user.
    let restarted = Store::open(file.clone()).unwrap();
    assert!(names_with(&fixture.0, ".tmp-").is_empty());
    assert!(!lock.exists());
    restarted.observe(&second, &fields("max-age=3600"), SystemTime::now(), Instant::now()).unwrap();
    assert!(restarted.transport_url(&plain, SystemTime::now(), Instant::now()).unwrap().secure);
    let reopened = Store::open(file).unwrap();
    assert!(reopened.transport_url(&plain, SystemTime::now(), Instant::now()).unwrap().secure);
    assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 1);
}

#[cfg(windows)]
#[test]
fn a_transport_security_save_waits_for_a_program_that_reads_the_file() {
    use crate::profile::file_replacement::tests::{Reader, MOMENT};
    let fixture = Fixture::new();
    let store = Store::open(fixture.file()).unwrap();
    let address = |host: &str, scheme: &str| crate::url::parse(&format!("{scheme}://{host}.test/")).unwrap().0;
    store.observe(&address("first", "https"), &fields("max-age=3600"), SystemTime::now(), Instant::now()).unwrap();
    let reader = Reader::of(&fixture.file(), MOMENT);
    store.observe(&address("second", "https"), &fields("max-age=3600"), SystemTime::now(), Instant::now()).unwrap();
    reader.end();
    let reopened = Store::open(fixture.file()).unwrap();
    for host in ["first", "second"] {
        assert!(reopened.transport_url(&address(host, "http"), SystemTime::now(), Instant::now()).unwrap().secure);
    }
    assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 1);
}
