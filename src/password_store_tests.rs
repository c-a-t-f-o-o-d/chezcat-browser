use super::*;

// Fixed keys and injected wrapping exist only in these isolated test fixtures.
// There is no public protector override or production plaintext fallback.
const TEST_KEY: [u8; 32] = [0x42; 32];
const TEST_WRAPPED: &[u8] = b"opaque test key wrapper";

struct Fixture {
    root: PathBuf,
    profile: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "chezcat-password-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&root).unwrap();
        let profile = root.join("profile.txt");
        Self { root, profile }
    }

    fn path(&self) -> PathBuf { vault_path(&self.profile).unwrap() }

    fn new_store(&self) -> Store {
        Store {
            path: Some(self.path()), original: None,
            #[cfg(windows)]
            selected_parent: Some(fs::canonicalize(&self.root).unwrap()),
            wrapped_key: TEST_WRAPPED.to_vec(), key: Some(SecretKey(TEST_KEY)),
            next_id: 1, entries: Vec::new(),
        }
    }

    fn reload(&self) -> Store {
        let bytes = read_snapshot(&self.path()).unwrap().unwrap();
        let loaded = decode_file(&bytes, test_unprotect).unwrap();
        Store {
            path: Some(self.path()), original: Some(bytes),
            #[cfg(windows)]
            selected_parent: Some(fs::canonicalize(&self.root).unwrap()),
            wrapped_key: loaded.wrapped_key, key: Some(loaded.key),
            next_id: loaded.next_id, entries: loaded.entries,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.root); }
}

fn test_unprotect(wrapped: &[u8]) -> Result<[u8; 32], String> {
    if wrapped == TEST_WRAPPED { Ok(TEST_KEY) } else { Err("Test key wrapper differs.".into()) }
}

fn entry(id: u64, origin: &str, username: &str, password: &str) -> Entry {
    Entry {
        id, origin: origin.into(), username: username.into(),
        password: SecretBytes(password.as_bytes().to_vec()),
    }
}

fn envelope(next_id: u64, entries: &[Entry]) -> Vec<u8> {
    let payload = encode_entries(next_id, entries).unwrap();
    encode_file(&TEST_KEY, TEST_WRAPPED, &payload.0).unwrap()
}

#[test]
fn exact_origins_require_https_or_literal_loopback() {
    assert_eq!(canonical_origin("HTTPS://EXAMPLE.COM:443/login?x=1#part").unwrap(), "https://example.com");
    // Follow the browser's serialized host identity, including a trailing dot.
    assert_eq!(canonical_origin("https://example.com./login").unwrap(), "https://example.com.");
    assert_eq!(canonical_origin("https://example.com:8443/login").unwrap(), "https://example.com:8443");
    assert_eq!(canonical_origin("http://localhost:3000/login").unwrap(), "http://localhost:3000");
    assert_eq!(canonical_origin("http://127.0.0.9/login").unwrap(), "http://127.0.0.9");
    assert_eq!(canonical_origin("http://[::1]:8000/login").unwrap(), "http://[::1]:8000");
    for site in [
        "http://example.com", "http://localhost.example.com", "http://example.localhost",
        "https://user:password@example.com", "https://example.com\\@evil.test",
        "http://127.1", "file:///tmp/passwords", "javascript:alert(1)",
    ] { assert!(canonical_origin(site).is_err(), "accepted {site}"); }
}

#[test]
fn accounts_update_deliberately_and_ids_never_alias_deleted_records() {
    let mut store = Store::memory();
    let first = store.upsert(None, "https://example.com/login", "Ada", "old").unwrap();
    assert_eq!(store.upsert(None, "https://EXAMPLE.com:443/", "Ada", "new\n密碼").unwrap(), first);
    assert_eq!(store.password(first).unwrap(), "new\n密碼");
    let second = store.upsert(None, "https://example.com", "ada", "lowercase account").unwrap();
    assert_ne!(first, second);
    assert!(store.upsert(Some(second), "https://example.com", "Ada", "collision").is_err());
    assert_eq!(store.password(second).unwrap(), "lowercase account");
    assert_eq!(store.matching_origin("https://example.com/other").unwrap().len(), 2);
    for site in ["https://sub.example.com", "https://example.com:8443", "https://example.net", "https://example.com."] {
        assert!(store.matching_origin(site).unwrap().is_empty());
    }
    store.remove(first).unwrap();
    store.remove(second).unwrap();
    assert!(store.password(first).is_err());
    assert!(store.upsert(Some(first), "https://example.com", "Ada", "stale edit").is_err());
    let third = store.upsert(None, "https://example.com", "Ada", "new record").unwrap();
    assert!(third > second);
    assert!(store.ensure_current().is_ok());
}

#[test]
fn independent_vaults_generate_independent_random_256_bit_keys() {
    let (first, first_wrapped) = generate_key(|_| Ok(b"first opaque DPAPI result".to_vec())).unwrap();
    let (second, second_wrapped) = generate_key(|_| Ok(b"second opaque DPAPI result".to_vec())).unwrap();
    assert_ne!(first.0, [0; 32]);
    assert_ne!(second.0, [0; 32]);
    assert_ne!(first.0, second.0);
    assert_ne!(first_wrapped, second_wrapped);
    assert!(generate_key(|_| Err("Protection unavailable".into())).is_err());
    assert!(generate_key(|_| Ok(Vec::new())).is_err());
}

#[test]
fn disk_contains_only_envelope_and_ciphertext_with_a_fresh_nonce_per_save() {
    let fixture = Fixture::new();
    let mut store = fixture.new_store();
    let secret = "unique-vault-secret-密碼-12345";
    let id = store.upsert(None, "https://private.example.test", "private-user@example.test", secret).unwrap();
    let first = fs::read(fixture.path()).unwrap();
    for plaintext in [secret.as_bytes(), b"private-user@example.test", b"https://private.example.test"] {
        assert!(!first.windows(plaintext.len()).any(|window| window == plaintext));
    }
    let reopened = fixture.reload();
    assert_eq!(reopened.password(id).unwrap(), secret);
    assert_eq!(reopened.record(id).unwrap().origin, "https://private.example.test");
    assert_eq!(reopened.key.as_ref().unwrap().0, TEST_KEY);
    store.upsert(Some(id), "https://private.example.test", "private-user@example.test", secret).unwrap();
    let second = fs::read(fixture.path()).unwrap();
    let nonce_start = MAGIC.len() + 8;
    assert_ne!(&first[nonce_start..nonce_start + 12], &second[nonce_start..nonce_start + 12]);
    assert_ne!(first, second);
    assert_eq!(store.key.as_ref().unwrap().0, TEST_KEY);
    assert_eq!(fixture.reload().password(id).unwrap(), secret);
    store.remove(id).unwrap();
    let mut after_deletion = fixture.reload();
    assert!(after_deletion.records().is_empty());
    assert!(after_deletion.upsert(None, "https://private.example.test", "private-user@example.test", secret).unwrap() > id);
    // No plaintext or temporary sibling survives a successful transaction.
    assert_eq!(fs::read_dir(&fixture.root).unwrap().count(), 1);
}

#[test]
fn every_envelope_byte_is_validated_and_wrong_keys_fail_closed() {
    let bytes = envelope(2, &[entry(1, "https://example.com", "Ada", "secret")]);
    for offset in 0..bytes.len() {
        let mut changed = bytes.clone();
        changed[offset] ^= 1;
        assert!(decode_file(&changed, test_unprotect).is_err(), "accepted mutation at {offset}");
    }
    for length in [0, MAGIC.len(), FIXED_HEADER - 1, bytes.len() - 1] {
        assert!(decode_file(&bytes[..length], test_unprotect).is_err());
    }
    assert!(decode_file(&bytes, |_| Ok([0x24; 32])).is_err());
    assert!(decode_file(&bytes, |_| Err("Another user or machine".into())).is_err());
    // Even if a test protector deliberately returns the same key, changing the
    // wrapped-key header must still fail the independent GCM authentication.
    let mut changed_wrapper = bytes.clone();
    changed_wrapper[FIXED_HEADER] ^= 1;
    assert!(decode_file(&changed_wrapper, |_| Ok(TEST_KEY)).is_err());
    let mut extended = bytes;
    extended.push(0);
    assert!(decode_file(&extended, test_unprotect).is_err());
}

#[test]
fn authenticated_payload_still_requires_valid_unique_canonical_records() {
    let cases = [
        (2, vec![entry(0, "https://example.com", "Ada", "secret")]),
        (1, vec![entry(1, "https://example.com", "Ada", "secret")]),
        (3, vec![entry(1, "https://example.com", "Ada", "secret"), entry(1, "https://elsewhere.test", "Lin", "secret")]),
        (3, vec![entry(1, "https://example.com", "Ada", "secret"), entry(2, "https://example.com", "Ada", "duplicate")]),
        (2, vec![entry(1, "https://EXAMPLE.COM/path", "Ada", "secret")]),
        (2, vec![entry(1, "http://example.com", "Ada", "secret")]),
        (2, vec![entry(1, "https://example.com", "Ada", "")]),
        (2, vec![entry(1, "https://example.com", "A\0da", "secret")]),
    ];
    for (next_id, entries) in cases {
        assert!(decode_file(&envelope(next_id, &entries), test_unprotect).is_err());
    }
}

#[test]
fn malformed_lengths_counts_text_and_trailing_payload_do_not_allocate_unboundedly() {
    let valid = encode_entries(2, &[entry(1, "https://example.com", "Ada", "secret")]).unwrap();
    let mut invalid_count = valid.0.clone();
    invalid_count[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(decode_entries(&invalid_count).is_err());
    let mut invalid_length = valid.0.clone();
    invalid_length[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(decode_entries(&invalid_length).is_err());
    let mut invalid_text = valid.0.clone();
    invalid_text[24] = 0xff;
    assert!(decode_entries(&invalid_text).is_err());
    let mut trailing = valid.0.clone();
    trailing.push(0);
    assert!(decode_entries(&trailing).is_err());
    assert!(decode_entries(&[0; 12]).is_err());
    for length in 0..valid.0.len() { assert!(decode_entries(&valid.0[..length]).is_err()); }
}

#[test]
fn concurrent_changes_are_rejected_for_both_actions_and_writes() {
    let fixture = Fixture::new();
    let mut first = fixture.new_store();
    let id = first.upsert(None, "https://example.com", "Ada", "before").unwrap();
    let mut stale = fixture.reload();
    first.upsert(Some(id), "https://example.com", "Ada", "after").unwrap();
    let current_bytes = fs::read(fixture.path()).unwrap();
    assert!(stale.ensure_current().is_err());
    assert!(stale.upsert(Some(id), "https://example.com", "Ada", "stale overwrite").is_err());
    assert_eq!(fs::read(fixture.path()).unwrap(), current_bytes);
    assert_eq!(stale.password(id).unwrap(), "before");
    assert_eq!(first.password(id).unwrap(), "after");
    assert_eq!(fs::read_dir(&fixture.root).unwrap().count(), 1);
}

#[test]
fn lock_and_readonly_errors_preserve_disk_and_the_in_memory_model() {
    let fixture = Fixture::new();
    let mut store = fixture.new_store();
    let id = store.upsert(None, "https://example.com", "Ada", "before").unwrap();
    let original = fs::read(fixture.path()).unwrap();
    let lock = WriterLock::acquire(&fixture.path()).unwrap();
    assert!(store.remove(id).is_err());
    assert_eq!(store.password(id).unwrap(), "before");
    assert_eq!(fs::read(fixture.path()).unwrap(), original);
    drop(lock);
    let mut readonly = fs::metadata(fixture.path()).unwrap().permissions();
    let previous = readonly.clone();
    readonly.set_readonly(true);
    fs::set_permissions(fixture.path(), readonly).unwrap();
    let failed = store.remove(id);
    fs::set_permissions(fixture.path(), previous).unwrap();
    assert!(failed.is_err());
    assert_eq!(store.password(id).unwrap(), "before");
    assert_eq!(fs::read(fixture.path()).unwrap(), original);
    assert_eq!(fs::read_dir(&fixture.root).unwrap().count(), 1);
}

#[test]
fn interrupted_or_modified_files_are_never_replaced_as_empty_stores() {
    let fixture = Fixture::new();
    let bytes = b"incomplete encrypted file from an interrupted writer";
    fs::write(fixture.path(), bytes).unwrap();
    assert!(Store::open(&fixture.profile).is_err());
    assert_eq!(fs::read(fixture.path()).unwrap(), bytes);
    let file = OpenOptions::new().write(true).open(fixture.path()).unwrap();
    file.set_len(MAX_FILE as u64 + 1).unwrap();
    drop(file);
    assert!(read_snapshot(&fixture.path()).is_err());
    assert_eq!(fs::metadata(fixture.path()).unwrap().len(), MAX_FILE as u64 + 1);
}

#[cfg(windows)]
#[test]
fn vault_parent_swap_must_not_load_a_different_file() {
    use std::os::windows::fs::symlink_dir;
    let fixture = Fixture::new();
    let selected_dir = fixture.root.join("selected");
    let other_dir = fixture.root.join("other");
    fs::create_dir(&selected_dir).unwrap();
    fs::create_dir(&other_dir).unwrap();
    let selected = selected_dir.join("profile.txt.passwords.vault");
    fs::write(&selected, b"selected vault").unwrap();
    fs::write(other_dir.join("profile.txt.passwords.vault"), b"different vault").unwrap();
    let probe = fixture.root.join("probe");
    if let Err(error) = symlink_dir(&other_dir, &probe) {
        assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
        return;
    }
    fs::remove_dir(&probe).unwrap();
    let changed = read_snapshot_with(&selected, || {
        fs::rename(&selected_dir, fixture.root.join("selected-old")).unwrap();
        symlink_dir(&other_dir, &selected_dir).unwrap();
    });
    assert!(changed.is_err(), "redirected vault loaded: {changed:?}");
    fs::remove_dir(&selected_dir).unwrap();
}

#[cfg(windows)]
#[test]
fn vault_final_link_swap_must_not_load_a_different_file() {
    use std::os::windows::fs::symlink_file;
    let fixture = Fixture::new();
    let selected = fixture.path();
    let other = fixture.root.join("other.vault");
    fs::write(&selected, b"selected vault").unwrap();
    fs::write(&other, b"different vault").unwrap();
    let probe = fixture.root.join("probe");
    if let Err(error) = symlink_file(&other, &probe) {
        assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
        return;
    }
    fs::remove_file(&probe).unwrap();
    let changed = read_snapshot_with(&selected, || {
        fs::remove_file(&selected).unwrap();
        symlink_file(&other, &selected).unwrap();
    });
    assert!(changed.is_err(), "redirected vault loaded: {changed:?}");
    fs::remove_file(&selected).unwrap();
}

#[cfg(windows)]
#[test]
fn redirected_vault_parent_must_not_receive_a_new_save() {
    use std::os::windows::fs::symlink_dir;
    let fixture = Fixture::new();
    let selected_dir = fixture.root.join("selected");
    let other_dir = fixture.root.join("other");
    fs::create_dir(&selected_dir).unwrap();
    fs::create_dir(&other_dir).unwrap();
    let probe = fixture.root.join("probe");
    if let Err(error) = symlink_dir(&other_dir, &probe) {
        assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
        return;
    }
    fs::remove_dir(&probe).unwrap();
    let selected = selected_dir.join("profile.txt.passwords.vault");
    let other_vault = other_dir.join("profile.txt.passwords.vault");
    let mut store = Store {
        path: Some(selected), original: None,
        selected_parent: Some(fs::canonicalize(&selected_dir).unwrap()),
        wrapped_key: TEST_WRAPPED.to_vec(), key: Some(SecretKey(TEST_KEY)),
        next_id: 1, entries: Vec::new(),
    };
    let result = store.commit_with(2, vec![entry(1, "https://example.com", "Ada", "secret")], || {
        fs::rename(&selected_dir, fixture.root.join("selected-old")).unwrap();
        symlink_dir(&other_dir, &selected_dir).unwrap();
    });
    assert!(result.is_err(), "redirected password-vault save succeeded");
    assert!(!other_vault.exists(), "encrypted vault was installed outside selected folder");
    assert!(store.records().is_empty(), "failed save changed the in-memory model");
    fs::remove_dir(&selected_dir).unwrap();
}

#[cfg(windows)]
#[test]
fn redirected_vault_ancestor_must_not_receive_a_new_save() {
    use std::os::windows::fs::symlink_dir;
    let fixture = Fixture::new();
    let selected_outer = fixture.root.join("selected-outer");
    let other_outer = fixture.root.join("other-outer");
    let selected_dir = selected_outer.join("inner");
    let other_dir = other_outer.join("inner");
    fs::create_dir_all(&selected_dir).unwrap();
    fs::create_dir_all(&other_dir).unwrap();
    let probe = fixture.root.join("probe");
    if let Err(error) = symlink_dir(&other_outer, &probe) {
        assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
        return;
    }
    fs::remove_dir(&probe).unwrap();
    let selected = selected_dir.join("profile.txt.passwords.vault");
    let other_vault = other_dir.join("profile.txt.passwords.vault");
    let mut store = Store {
        path: Some(selected), original: None,
        selected_parent: Some(fs::canonicalize(&selected_dir).unwrap()),
        wrapped_key: TEST_WRAPPED.to_vec(), key: Some(SecretKey(TEST_KEY)),
        next_id: 1, entries: Vec::new(),
    };
    let result = store.commit_with(2, vec![entry(1, "https://example.com", "Ada", "secret")], || {
        fs::rename(&selected_outer, fixture.root.join("selected-old")).unwrap();
        symlink_dir(&other_outer, &selected_outer).unwrap();
    });
    assert!(result.is_err(), "redirected password-vault ancestor save succeeded");
    assert!(!other_vault.exists(), "encrypted vault was installed outside selected folder");
    assert!(store.records().is_empty(), "failed save changed the in-memory model");
    fs::remove_dir(&selected_outer).unwrap();
}

#[cfg(windows)]
#[test]
fn transient_parent_swap_cannot_split_vault_writer_lock() {
    use std::cell::Cell;
    use std::os::windows::fs::symlink_dir;
    let fixture = Fixture::new();
    let selected_dir = fixture.root.join("selected");
    let other_dir = fixture.root.join("other");
    let moved = fixture.root.join("selected-old");
    fs::create_dir(&selected_dir).unwrap();
    fs::create_dir(&other_dir).unwrap();
    let profile = selected_dir.join("profile.txt");
    let vault = vault_path(&profile).unwrap();
    let other_lock = other_dir.join("profile.txt.passwords.vault.lock");
    let mut store = Store {
        path: Some(vault.clone()), original: None,
        selected_parent: Some(fs::canonicalize(&selected_dir).unwrap()),
        wrapped_key: TEST_WRAPPED.to_vec(), key: Some(SecretKey(TEST_KEY)),
        next_id: 1, entries: Vec::new(),
    };
    let split = Cell::new(false);
    let result = store.commit_with_lock(2, vec![entry(1, "https://example.com", "Ada", "secret")], || {}, |path| {
        fs::rename(&selected_dir, &moved).unwrap();
        symlink_dir(&other_dir, &selected_dir).unwrap();
        let lock = WriterLock::acquire(path)?;
        split.set(other_lock.exists());
        fs::remove_dir(&selected_dir).unwrap();
        fs::rename(&moved, &selected_dir).unwrap();
        Ok(lock)
    });
    assert!(split.get(), "fixture did not acquire the alternate vault lock");
    assert!(result.is_err(), "vault save used a lock in the alternate folder: {result:?}");
    assert!(!vault.exists(), "vault was written without a selected-folder lock");
    assert!(store.records().is_empty());
}

#[cfg(windows)]
#[test]
fn writer_lock_cleanup_must_not_delete_a_substituted_lock_file() {
    let fixture = Fixture::new();
    let lock = WriterLock::acquire(&fixture.path()).unwrap();
    assert!(WriterLock::acquire(&fixture.path()).is_err(), "second writer acquired a held lock");
    let original = fixture.root.join("moved-original-lock");
    match fs::rename(&lock.path, &original) {
        Ok(()) => {
            fs::write(&lock.path, b"unrelated writer lock").unwrap();
            let replacement = lock.path.clone();
            drop(lock);
            assert_eq!(fs::read(&replacement).unwrap(), b"unrelated writer lock",
                "cleanup removed a different writer's lock");
        }
        Err(error) => {
            assert!(matches!(error.raw_os_error(), Some(5 | 32)),
                "unexpected lock rename error: {error}");
            let path = lock.path.clone();
            assert!(path.exists());
            drop(lock);
            assert!(!path.exists(), "owned lock survived handle close");
            let again = WriterLock::acquire(&fixture.path()).unwrap();
            drop(again);
            assert!(!path.exists(), "reacquired lock survived handle close");
        }
    }
}

#[cfg(windows)]
#[test]
fn failed_stage_cleanup_must_not_delete_a_substituted_vault_file() {
    let fixture = Fixture::new();
    let stage = Temporary::create(&fixture.path()).unwrap();
    let moved = fixture.root.join("moved-owned-stage");
    fs::rename(&stage.path, &moved).unwrap();
    fs::write(&stage.path, b"unrelated staged file").unwrap();
    let replacement = stage.path.clone();
    drop(stage);
    assert!(!moved.exists(), "owned failed vault stage survived cleanup");
    assert_eq!(fs::read(&replacement).unwrap(), b"unrelated staged file",
        "failed vault stage cleanup removed a different file");
}

#[cfg(windows)]
#[test]
fn substituted_stage_name_must_not_install_foreign_vault_bytes() {
    let fixture = Fixture::new();
    let vault = fixture.path();
    let mut stage = Temporary::create(&vault).unwrap();
    stage.file.as_mut().unwrap().write_all(b"owned encrypted bytes").unwrap();
    stage.file.as_ref().unwrap().sync_all().unwrap();
    let moved = fixture.root.join("moved-owned-stage");
    fs::rename(&stage.path, &moved).unwrap();
    fs::write(&stage.path, b"foreign staged bytes").unwrap();
    let replacement = stage.path.clone();

    crate::profile::file_replacement::replace(stage.file.as_ref().unwrap(), &vault, "the encrypted vault", || Ok(())).unwrap();
    stage.installed = true;
    assert_eq!(fs::read(&vault).unwrap(), b"owned encrypted bytes");
    assert_eq!(fs::read(&replacement).unwrap(), b"foreign staged bytes");
}

#[test]
fn profile_filenames_are_distinct_and_reading_missing_vaults_has_no_side_effects() {
    let fixture = Fixture::new();
    let other = fixture.root.join("profile.json");
    assert_ne!(vault_path(&fixture.profile).unwrap(), vault_path(&other).unwrap());
    assert_eq!(fixture.path().file_name().unwrap(), "profile.txt.passwords.vault");
    let store = Store::open(&fixture.profile).unwrap();
    assert!(store.records().is_empty());
    assert!(store.ensure_current().is_ok());
    assert_eq!(fs::read_dir(&fixture.root).unwrap().count(), 0);
}

#[cfg(windows)]
#[test]
fn fresh_profile_parent_opens_without_creating_it_and_first_save_succeeds() {
    let fixture = Fixture::new();
    let parent = fixture.root.join("new").join("nested");
    let profile = parent.join("profile.txt");
    let mut store = Store::open(&profile).unwrap();
    assert!(!parent.exists(), "opening the vault created the profile folder");
    store.wrapped_key = TEST_WRAPPED.to_vec();
    store.key = Some(SecretKey(TEST_KEY));
    store.commit_with(2, vec![entry(1, "https://example.com", "Ada", "secret")], || ()).unwrap();
    assert!(parent.join("profile.txt.passwords.vault").exists());
}

#[cfg(not(target_os = "windows"))]
#[test]
fn unavailable_os_protection_cannot_persist_or_change_a_new_store() {
    let fixture = Fixture::new();
    let mut store = Store::open(&fixture.profile).unwrap();
    assert!(store.upsert(None, "https://example.com", "Ada", "secret").is_err());
    assert!(store.key.is_none());
    assert!(store.records().is_empty());
    assert!(!fixture.path().exists());
    assert_eq!(fs::read_dir(&fixture.root).unwrap().count(), 0);
}

#[test]
fn rejected_credentials_and_oversize_snapshots_do_not_change_records() {
    let mut store = Store::memory();
    let id = store.upsert(None, "https://example.com", "Ada", "before").unwrap();
    for (username, secret) in [("Ada", ""), ("A\0da", "secret"), ("Ada", "secret\0value")] {
        assert!(store.upsert(Some(id), "https://example.com", username, secret).is_err());
    }
    assert!(store.upsert(Some(id), "https://example.com", "Ada", &"x".repeat(MAX_PAYLOAD)).is_err());
    assert_eq!(store.password(id).unwrap(), "before");
    assert_eq!(store.records().len(), 1);
}

#[cfg(unix)]
#[test]
fn symbolic_links_are_rejected_and_ciphertext_files_have_private_permissions() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let fixture = Fixture::new();
    let mut store = fixture.new_store();
    store.upsert(None, "https://example.com", "Ada", "secret").unwrap();
    assert_eq!(fs::metadata(fixture.path()).unwrap().permissions().mode() & 0o777, 0o600);
    let target = fixture.root.join("saved-ciphertext");
    fs::rename(fixture.path(), &target).unwrap();
    symlink(&target, fixture.path()).unwrap();
    assert!(read_snapshot(&fixture.path()).is_err());
    assert!(store.ensure_current().is_err());
}

#[test]
fn second_process_holds_a_password_save() {
    let Some(profile) = crate::profile::abandoned_save_files::tests::held_target() else { return };
    let mut store = Store {
        path: Some(vault_path(&profile).unwrap()), original: None,
        #[cfg(windows)]
        selected_parent: Some(fs::canonicalize(profile.parent().unwrap()).unwrap()),
        wrapped_key: TEST_WRAPPED.to_vec(), key: Some(SecretKey(TEST_KEY)),
        next_id: 1, entries: Vec::new(),
    };
    let _ = store.commit_with_lock(2, vec![entry(1, "https://example.com", "Ada", "secret")], || {}, |path| {
        let _lock = WriterLock::acquire(path)?;
        crate::profile::abandoned_save_files::tests::hold()
    });
}

#[cfg(windows)]
#[test]
fn a_password_save_cut_short_by_an_abnormal_exit_is_recovered() {
    use crate::profile::abandoned_save_files::tests::{names_with, Holder};
    let fixture = Fixture::new();
    let lock = sibling(&fixture.path(), ".lock");
    let saved = || vec![entry(1, "https://example.com", "Ada", "secret")];

    let holder = Holder::start("password_store::tests::second_process_holds_a_password_save", &fixture.profile);
    assert!(lock.exists());
    // A running browser keeps its lock.
    let mut store = fixture.new_store();
    assert!(store.commit_with(2, saved(), || ()).unwrap_err().contains("Cannot lock the password vault"));
    assert!(lock.exists());
    assert!(!fixture.path().exists());

    holder.end_abnormally();
    // Windows removes this lock with its process. After a power loss the lock
    // and a staged vault stay behind, and nothing holds them.
    assert!(!lock.exists());
    fs::write(&lock, b"").unwrap();
    fs::write(sibling(&fixture.path(), ".tmp-812-0"), b"half a vault").unwrap();

    // The next start and the next save need no help from the user.
    assert!(Store::open(&fixture.profile).unwrap().entries.is_empty());
    assert!(names_with(&fixture.root, ".tmp-").is_empty());
    assert!(lock.exists());
    store.commit_with(2, saved(), || ()).unwrap();
    assert!(!lock.exists());
    assert_eq!(fixture.reload().entries.len(), 1);
    assert_eq!(fs::read_dir(&fixture.root).unwrap().count(), 1);
}

#[cfg(windows)]
#[test]
fn a_password_save_waits_for_a_program_that_reads_the_file() {
    use crate::profile::file_replacement::tests::{Reader, MOMENT};
    let fixture = Fixture::new();
    let mut store = fixture.new_store();
    store.commit_with(2, vec![entry(1, "https://example.com", "Ada", "secret")], || ()).unwrap();
    let reader = Reader::of(&fixture.path(), MOMENT);
    store.commit_with(3, vec![entry(2, "https://example.com", "Eve", "other")], || ()).unwrap();
    reader.end();
    assert_eq!(fixture.reload().entries[0].id, 2);
    assert_eq!(fs::read_dir(&fixture.root).unwrap().count(), 1);
}
