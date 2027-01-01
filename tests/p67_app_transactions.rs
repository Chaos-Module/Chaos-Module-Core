// SPDX-License-Identifier: Apache-2.0
#![allow(dead_code, unnecessary_transmutes)]
include!("p67_storage_fixture.rs");
type Result<T> = core::result::Result<T, i32>;
const BAD: i32 = -74;
const STALE: i32 = -116;
#[path = "../core/src/platform/p67_apps/catalog.rs"]
mod catalog;
#[path = "../core/src/platform/p67_apps/journal.rs"]
mod journal;
#[path = "../core/src/platform/p67_apps/json.rs"]
mod json;
#[path = "../core/src/platform/p67_apps/prefs.rs"]
mod prefs;
fn digest(bytes: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).into()
}
const EXTENSION_RECORD: &[u8] = b"/data/cube/fixture/settings/local.bin\0";
#[cfg(chaos_p65)]
const A: &[u8] = b"/data/quickapp/apps.json\0";
#[cfg(chaos_p65)]
const B: &[u8] = b"/data/quickapp/apps.json_hide\0";
#[cfg(not(chaos_p65))]
const A: &[u8] = b"/data/apps.json\0";
#[cfg(not(chaos_p65))]
const B: &[u8] = b"/data/apps.json_hide\0";
const MODE: &[u8] = b"/data/chaos/appmgr_apply.cfg\0";
fn bytes(data: &[u8]) -> journal::Bytes {
    let mut out = journal::Bytes::zeroed(data.len()).unwrap();
    out.copy_from_slice(data);
    out
}
fn update() -> [Option<journal::Bytes>; journal::COUNT] {
    [
        Some(bytes(b"all")),
        Some(bytes(b"none")),
        None,
        None,
        Some(bytes(b"21")),
        None,
    ]
}
fn setup() {
    fs(|s| *s = Fs::default());
    put(A, b"active");
    put(B, b"hidden");
}
fn rolled_back() {
    let old = journal::snapshot().unwrap();
    assert_eq!(&old[0][..], b"active");
    assert_eq!(&old[1][..], b"hidden");
    assert!(old[4].is_empty());
    fs(|s| {
        assert_eq!(s.files.len(), 2);
        assert!(s.handles.is_empty());
    });
}
#[test]
fn display_checks_yield_on_time_or_bytes_without_holding_files() {
    setup();
    put(A, &[b'a'; 18_000]);
    let expected = journal::revision(&journal::snapshot().unwrap());
    let mut check = journal::DisplayCheck::new();
    fs(|s| s.clock.extend([100, 102]));
    assert_eq!(check.advance(&expected), Ok(None));
    fs(|s| assert!(s.handles.is_empty()));
    // Without a clock, no tick may consume more than 16 blocks of 512 B.
    for _ in 0..2 {
        assert_eq!(check.advance(&expected), Ok(None));
        fs(|s| assert!(s.handles.is_empty()));
    }
    assert_eq!(check.advance(&expected), Ok(Some(true)));
    fs(|s| assert!(s.handles.is_empty()));
    put(B, b"Hidden");
    let mut changed = journal::DisplayCheck::new();
    assert_eq!(changed.advance(&expected), Ok(None));
    assert_eq!(changed.advance(&expected), Ok(None));
    assert_eq!(changed.advance(&expected), Ok(Some(false)));
    fs(|s| assert!(s.handles.is_empty()));
}

#[test]
fn display_check_rejects_interrupted_publication_and_resized_sources() {
    setup();
    put(A, &[b'a'; 1200]);
    let expected = journal::revision(&journal::snapshot().unwrap());
    let mut check = journal::DisplayCheck::new();
    fs(|s| s.clock.extend([10, 12]));
    assert_eq!(check.advance(&expected), Ok(None));
    put(A, b"changed");
    assert_eq!(check.advance(&expected), Err(STALE));
    fs(|s| assert!(s.handles.is_empty()));
    setup();
    let expected = journal::revision(&journal::snapshot().unwrap());
    let mut check = journal::DisplayCheck::new();
    fs(|s| s.clock.extend([100, 103]));
    assert_eq!(check.advance(&expected), Ok(None));
    put(b"/data/chaos/apps.commit\0", b"unfinished");
    assert_eq!(check.advance(&expected), Err(STALE));
    fs(|s| assert!(s.handles.is_empty()));
    setup();
    put(A, b"");
    assert_eq!(journal::DisplayCheck::new().advance(&expected), Err(BAD));
    fs(|s| assert!(s.handles.is_empty()));
}

#[test]
fn prepare_or_publish_failure_leaves_both_lists_intact() {
    for phase in 0..5 {
        setup();
        let old = journal::snapshot().unwrap();
        fs(|s| match phase {
            0 => s.short = true,
            1 => s.fail_sync = true,
            _ => s.fail_on = Some([A, B, MODE][phase - 2].to_vec()),
        });
        assert!(journal::commit(&old, &update()).is_err());
        rolled_back();
    }
    setup();
    let old = journal::snapshot().unwrap();
    journal::commit(&old, &update()).unwrap();
    let out = journal::snapshot().unwrap();
    assert_eq!(&out[0][..], b"all");
    assert_eq!(&out[1][..], b"none");
    assert_eq!(&out[4][..], b"21");
    assert_eq!(journal::commit(&old, &update()), Err(STALE));
    fs(|s| assert_eq!(s.files.len(), 3));
}
#[test]
fn next_open_recovers_interrupted_publish_but_never_overwrites_a_newer_catalog() {
    for name in [A, B, MODE] {
        setup();
        fs(|s| s.interrupt_on = Some(name.to_vec()));
        assert!(std::panic::catch_unwind(|| journal::commit(
            &journal::snapshot().unwrap(),
            &update()
        ))
        .is_err());
        rolled_back();
    }
    setup();
    fs(|s| s.interrupt_on = Some(B.to_vec()));
    assert!(
        std::panic::catch_unwind(|| journal::commit(&journal::snapshot().unwrap(), &update()))
            .is_err()
    );
    put(A, b"other writer");
    assert!(matches!(journal::snapshot(), Err(-117)));
    p67_storage::matches(A, b"other writer").unwrap();
    p67_storage::matches(B, b"hidden").unwrap();
}
#[path = "../core/src/platform/p67_apps/snapshot.rs"]
mod snapshot;
#[path = "../core/src/platform/p67_apps/preview.rs"]
mod preview;

#[test]
fn idle_launcher_can_renew_expired_display_only_after_a_complete_match() {
    let mut apps = catalog::EMPTY.to_vec();
    apps.resize(10_000, b' ');
    put(A, &apps);
    let display = snapshot::Snapshot::load().unwrap().display_only().unwrap();
    let mut p = preview::Preview::from_display(display, 100);
    assert_eq!(p.prepare(true, Some(24_999)), Ok(false));
    assert!(p.fresh(Some(30_099)));
    assert!(!p.fresh(Some(30_100)));
    assert_eq!(p.prepare(false, Some(40_000)), Ok(false));
    assert!(!p.fresh(Some(101))); // rolling the clock back cannot revive expired rows
    assert_eq!(p.prepare(true, Some(41_000)), Ok(true));
    assert!(!p.fresh(Some(41_000)));
    assert_eq!(p.prepare(false, Some(41_010)), Ok(false)); // interrupted by navigation
    assert_eq!(p.prepare(true, Some(41_100)), Ok(true));
    assert!(!p.fresh(Some(41_100)));
    assert_eq!(p.prepare(true, Some(41_250)), Ok(true));
    assert!(p.fresh(Some(41_250)));
    assert_eq!(p.at, 41_100);
    assert_eq!(p.prepare(true, Some(41_400)), Ok(false));
    assert!(!p.fresh(None));
    fs(|s| assert!(s.handles.is_empty()));
}

#[test]
fn idle_preparation_does_not_recover_or_accept_changed_data() {
    put(A, catalog::EMPTY);
    fs(|s| s.clock.push_back(1));
    let mut p = unsafe { preview::Preview::capture(snapshot::Snapshot::load().unwrap()) }.unwrap();
    put(B, catalog::EMPTY);
    assert_eq!(p.prepare(false, Some(33_000)), Ok(false));
    assert_eq!(p.prepare(true, Some(33_010)), Err(STALE));
    assert!(!p.fresh(Some(33_010)));
    let log = b"/data/chaos/apps.commit\0";
    put(log, b"unfinished");
    assert_eq!(p.prepare(false, Some(34_000)), Ok(false));
    assert_eq!(p.prepare(true, Some(34_100)), Err(STALE));
    fs(|s| {
        assert_eq!(s.files[log.as_slice()], b"unfinished");
        assert!(s.handles.is_empty());
    });
}

#[test]
fn multi_file_transition_preserves_hidden_state_and_refuses_stale_indices() {
    use catalog::{EXCLUDED, HIDDEN};
    use snapshot::Snapshot;
    put(A,br#"{"InstalledApps":[{"package":"com.a"},{"package":"com.b","locked":true},{"package":"com.c"}]}"#);
    let mut first = Snapshot::load().unwrap();
    assert!(first.deep);
    assert_eq!(first.validate(&first.revision, 2, true), Err(-13));
    assert_eq!(first.validate(&first.revision, 8, true), Err(-22));
    first.book_mut().rows[0].entry.flags |= HIDDEN;
    first.book_mut().rows[2].entry.flags |= EXCLUDED;
    first.save(true, true, false).unwrap();
    let mut hidden = Snapshot::load().unwrap();
    assert!(hidden.book().rows[2].entry.hidden());
    assert_eq!(hidden.validate(&first.revision, 1, true), Err(STALE));
    assert_eq!(hidden.validate(&hidden.revision, 6, true), Err(-13));
    assert_eq!(first.save(true, true, false), Err(STALE));
    hidden.deep = false;
    hidden.save(true, false, true).unwrap();
    let mut ordinary = Snapshot::load().unwrap();
    assert!(!ordinary.deep);
    assert_eq!(ordinary.book().rows[2].source, 0);
    assert!(ordinary.book().rows[2].entry.hidden());
    assert_eq!(ordinary.book().rows[1].entry.flags, EXCLUDED);
    ordinary.book_mut().rows[2].entry.flags &= !HIDDEN;
    ordinary.save(true, false, false).unwrap();
    assert!(!Snapshot::load().unwrap().book().rows[2].entry.hidden());
}

#[path = "../core/src/platform/p67_apps/size.rs"]
mod size;
#[test]
fn scan_limits_per_tick_and_closes_descriptors_when_cancelled() {
    let mut pkg = [0; 44];
    pkg[..7].copy_from_slice(b"com.one");
    put(b"/data/app\0", b"");
    let mut directory = Vec::new();
    for i in 0..60 {
        let file = format!("file{i}");
        let mut record = [0u8; 98];
        record[0] = 8;
        record[1..1 + file.len()].copy_from_slice(file.as_bytes());
        directory.extend_from_slice(&record);
        put(format!("/data/app/com.one/{file}\0").as_bytes(), b"abc");
    }
    let mut link = [0u8; 98];
    link[0] = 10;
    link[1..5].copy_from_slice(b"link");
    directory.extend_from_slice(&link);
    put(b"/data/app/com.one\0", &directory);
    let mut scan = size::Scan::new(pkg, [0; 32]);
    // Four steps (open plus three entries) exhaust the 3 ms budget
    // even if the millisecond counter wrapped while reading the directory.
    fs(|s| s.clock.extend([u32::MAX - 1, 1]));
    assert!(!scan.advance());
    assert!(scan.result.is_none());
    fs(|s| assert_eq!(s.handles.values().next().unwrap().1, 3 * 98));
    // Without a clock, continue from the same cursor for at most 24 steps.
    assert!(!scan.advance());
    fs(|s| assert_eq!(s.handles.values().next().unwrap().1, 27 * 98));
    drop(scan);
    fs(|s| assert!(s.handles.is_empty()));
    let mut scan = size::Scan::new(pkg, [0; 32]);
    for _ in 0..10 {
        scan.advance();
    }
    assert_eq!(scan.result, Some(Ok(180)));
    fs(|s| assert!(s.handles.is_empty()));
}

#[test]
fn pending_removal_keeps_hidden_intent_and_forgets_only_a_confirmed_absence() {
    use catalog::{EXCLUDED, HIDDEN};
    use snapshot::Snapshot;
    fs(|s| *s = Fs::default());
    put(
        A,
        br#"{"InstalledApps":[{"package":"com.aa"},{"package":"com.bb"}]}"#,
    );
    let mut s = Snapshot::load().unwrap();
    s.book_mut().rows[0].entry.flags |= EXCLUDED | HIDDEN;
    s.book_mut().rows[1].entry.flags |= EXCLUDED | HIDDEN;
    s.save(true, true, false).unwrap();

    let mut s = Snapshot::load().unwrap();
    let one = s.book().rows[0].entry.package;
    s.prepare_uninstall(1).unwrap();
    let s = Snapshot::load().unwrap();
    assert_eq!(s.book().rows[0].source, 0);
    assert_eq!(s.book().rows[0].entry.flags, HIDDEN | EXCLUDED);
    assert_eq!(s.book().rows[1].source, 1);
    assert_eq!(s.finish_uninstall(&[one]), Err(STALE));
    s.finish_uninstall(&[]).unwrap();
    let mut restored = Snapshot::load().unwrap();
    assert!(restored
        .book()
        .entries()
        .iter()
        .all(|r| r.source == 1 && r.entry.flags == HIDDEN | EXCLUDED));
    restored.prepare_uninstall(1).unwrap();
    // Native removal owns the active file. The remaining row keeps both preferences.
    put(A, catalog::EMPTY);
    let after = Snapshot::load().unwrap();
    after.finish_uninstall(&[one]).unwrap();
    let other = Snapshot::load().unwrap();
    assert_eq!(other.book().count, 1);
    assert_eq!(other.book().rows[0].entry.flags, HIDDEN | EXCLUDED);
    put(A, br#"{"InstalledApps":[{"package":"com.aa"}]}"#);
    let reinstalled = Snapshot::load().unwrap();
    assert_eq!(reinstalled.book().rows[0].entry.flags, 0);
}

#[test]
fn startup_reconciles_old_hidden_intent_without_moving_protected_apps() {
    use snapshot::Snapshot;
    fs(|s| *s = Fs::default());
    put(
        A,
        br#"{"InstalledApps":[{"package":"com.keep"},{"package":"com.lock","locked":true}]}"#,
    );
    let mut keep = [0; prefs::KEEP_LEN];
    keep[..4].copy_from_slice(b"KH01");
    keep[4..12].copy_from_slice(b"com.keep");
    keep[48..56].copy_from_slice(b"com.lock");
    put(b"/data/chaos/appmgr_keep.bin\0", &keep);
    let s = Snapshot::load().unwrap();
    assert!(s.needs_migration() && s.watch_hidden());
    s.save(true, false, false).unwrap();
    let s = Snapshot::load().unwrap();
    assert!(!s.needs_migration() && s.watch_hidden());
    assert_eq!(s.book().rows[0].source, 0);
    assert!(s.book().rows[0].entry.locked());
    assert_eq!(s.book().rows[1].source, 1);
    assert!(s.book().rows[1].entry.hidden());
    // An old entry for a temporarily absent app still needs re-registration
    // monitoring. Clearing the last present entry does not.
    put(A, catalog::EMPTY);
    put(B, catalog::EMPTY);
    put(b"/data/chaos/appmgr_keep.bin\0", &keep);
    assert!(Snapshot::load().unwrap().watch_hidden());
    put(
        A,
        br#"{"InstalledApps":[{"package":"com.keep"},{"package":"com.lock"}]}"#,
    );
    let mut clear = Snapshot::load().unwrap();
    for row in &mut clear.book_mut().rows[..2] {
        row.entry.flags = 0;
    }
    assert!(!clear.watch_hidden());
}

#[test]
fn bounded_inspection_cannot_publish_truncated_duplicate_or_invalid_data() {
    use catalog::{DUPLICATE, MAX_JSON, OVERSIZE, TRUNCATED};
    use snapshot::{Snapshot, INVALID_PREFERENCES};
    let items = (0..65)
        .map(|i| format!(r#"{{"package":"org.app{i}"}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let over_count = format!(r#"{{"InstalledApps":[{items}]}}"#);
    let duplicate = r#"{"InstalledApps":[{"package":"org.a","label":"First"},{"package":"org.a","label":"Second"}]}"#;
    let one = r#"{"InstalledApps":[{"package":"org.a"}]}"#;
    let large = format!("{one}{}", " ".repeat(MAX_JSON));
    for (doc, issue, count) in [
        (duplicate, DUPLICATE, 1),
        (&large, OVERSIZE, 1),
        (&over_count, TRUNCATED, 64),
        (one, INVALID_PREFERENCES, 1),
    ] {
        fs(|s| *s = Fs::default());
        put(A, doc.as_bytes());
        if issue == INVALID_PREFERENCES {
            put(MODE, b"bad");
            let mut bad = [0; prefs::KEEP_LEN];
            bad[..9].copy_from_slice(b"KH01org.a");
            bad[48..53].copy_from_slice(b"org.a");
            put(b"/data/chaos/appmgr_keep.bin\0", &bad);
        }
        assert!(Snapshot::load().is_err());
        let mut s = Snapshot::listing().unwrap();
        assert_eq!(s.issues, issue);
        assert_eq!(s.book().count, count);
        if issue == DUPLICATE {
            assert_eq!(catalog::name(&s.book().rows[0].entry.name), b"First");
        }
        assert!(!s.book().rows[0].entry.hidden());
        assert_eq!(s.save(true, true, true), Err(-30));
        assert_eq!(s.prepare_uninstall(1), Err(-30));
        assert_eq!(s.finish_uninstall(&[]), Err(-30));
        p67_storage::matches(A, doc.as_bytes()).unwrap();
        fs(|s| assert!(s.handles.is_empty()));
    }
}

#[test]
fn sealed_record_and_visibility_commit_recover_as_one_unit() {
    let scope = b"/data/chaos/appmgr_scope.bin\0";
    for name in [A, B, scope, EXTENSION_RECORD] {
        setup();
        put(EXTENSION_RECORD, b"old record");
        let old = journal::snapshot().unwrap();
        let mut plan = update();
        plan[5] = Some(bytes(b"managed"));
        fs(|s| s.interrupt_on = Some(name.to_vec()));
        assert!(std::panic::catch_unwind(|| journal::commit_with_record(
            &old,
            &plan,
            Some((b"old record", b"new record"))
        ))
        .is_err());
        journal::recover().unwrap();
        p67_storage::matches(A, b"active").unwrap();
        p67_storage::matches(B, b"hidden").unwrap();
        p67_storage::matches(scope, b"").unwrap();
        p67_storage::matches(EXTENSION_RECORD, b"old record").unwrap();
        assert_eq!(
            journal::commit_with_record(&old, &plan, Some((b"wrong", b"new record"))),
            Err(STALE)
        );
        journal::commit_with_record(&old, &plan, Some((b"old record", b"new record"))).unwrap();
        p67_storage::matches(scope, b"managed").unwrap();
        p67_storage::matches(EXTENSION_RECORD, b"new record").unwrap();
        fs(|s| assert!(s.handles.is_empty()));
    }
}

#[test]
fn previous_five_file_journal_still_recovers() {
    setup();
    let mut log = [0u8; 8 + 5 * 64 + 32];
    log[..6].copy_from_slice(b"AMJ1\x01\x01");
    log[8..40].copy_from_slice(&digest(b"before"));
    log[40..72].copy_from_slice(&digest(b"active"));
    let checksum = digest(&log[..328]);
    log[328..].copy_from_slice(&checksum);
    put(b"/data/chaos/apps-visible.before\0", b"before");
    put(b"/data/chaos/apps.commit\0", &log);
    journal::recover().unwrap();
    p67_storage::matches(A, b"before").unwrap();
    fs(|s| assert_eq!(s.files.len(), 2));
}

#[test]
fn independent_scopes_survive_manager_changes_and_reboots() {
    use catalog::{name, HIDDEN};
    use snapshot::Snapshot;
    const SCOPE: &[u8] = b"/data/chaos/appmgr_scope.bin\0";
    for mode in [b"20", b"21"] {
        fs(|s| *s = Fs::default());
        put(A, br#"{"schema":7,"InstalledApps":[{"package":"org.z","extra":[5]},{"package":"org.a"},{"package":"org.protected","locked":true},{"package":"org.b"}]}"#);
        put(MODE, mode);
        let mut s = Snapshot::load().unwrap();
        s.book_mut().rows[1].entry.flags |= HIDDEN;
        s.save(true, false, false).unwrap();
        let mut s = Snapshot::load().unwrap();
        let original = s.revision;
        let all = |p: &catalog::Package| {
            assert_ne!(name(p), b"org.protected");
            Ok(true)
        };
        assert_eq!(s.scope(all, None), Ok(true));
        let mut s = Snapshot::load().unwrap();
        assert_ne!(s.revision, original);
        assert_eq!(name(&s.book().rows[0].entry.package), b"org.protected");
        assert_eq!(s.prepare_uninstall(2), Err(-13));
        for r in &s.book().entries()[1..] {
            assert!(r.scoped && r.source == 1);
            assert_eq!(r.entry.hidden(), name(&r.entry.package) == b"org.a");
        }
        let revision = s.revision;
        fs(|f| f.fail_sync = true);
        assert_eq!(s.scope(all, None), Ok(false));
        fs(|f| assert!(std::mem::take(&mut f.fail_sync)));
        assert_eq!(Snapshot::load().unwrap().revision, revision);
        s.deep = !s.deep;
        let idx = s
            .book()
            .entries()
            .iter()
            .position(|r| name(&r.entry.package) == b"org.z")
            .unwrap();
        s.book_mut().rows[idx].entry.flags |= HIDDEN;
        s.save(true, false, true).unwrap();
        let mut s = Snapshot::load().unwrap();
        assert!(s.book().entries()[1..]
            .iter()
            .all(|r| r.scoped && r.source == 1));
        s.scope(|_| Ok(false), None).unwrap();
        let s = Snapshot::load().unwrap();
        for r in s.book().entries() {
            let manual = matches!(name(&r.entry.package), b"org.a" | b"org.z");
            assert_eq!(r.entry.hidden(), manual);
            assert_eq!(r.source, usize::from(s.deep && manual));
            assert!(!r.scoped);
        }
        fs(|f| {
            assert!(f.files[&A.to_vec()]
                .windows(10)
                .any(|s| s == b"\"schema\":7"));
            assert!(f.files[&A.to_vec()]
                .windows(11)
                .chain(f.files[&B.to_vec()].windows(11))
                .any(|s| s == b"\"extra\":[5]"));
            assert!(f.handles.is_empty());
            f.files.get_mut(SCOPE).unwrap()[5] ^= 1;
        });
        assert!(matches!(Snapshot::load(), Err(BAD)));
        assert_ne!(Snapshot::listing().unwrap().issues, 0);
    }
}

#[test]
fn legacy_scope_upgrade_keeps_manual_bits_and_links_receipts_by_package() {
    use snapshot::Snapshot;
    const SCOPE: &[u8] = b"/data/chaos/appmgr_scope.bin\0";
    fs(|s| *s = Fs::default());
    put(A, br#"{"InstalledApps":[{"package":"org.a"}]}"#);
    put(
        B,
        br#"{"InstalledApps":[{"package":"org.z","hideFlag":true}]}"#,
    );
    let mut old = b"AP01".to_vec();
    old.extend_from_slice(b"org.z");
    old.resize(48, 0);
    old.push(1);
    old.extend_from_slice(&digest(&old));
    put(SCOPE, &old);
    let mut s = Snapshot::load().unwrap();
    assert!(s.book().rows[1].scoped && s.book().rows[1].entry.hidden());
    assert!(s.receipt(&s.book().rows[1]).is_empty());
    let mut captures = 0;
    s.scope_with(|_| Ok(true), None, &mut |r| {
        captures += 1;
        Ok(Some(bytes(catalog::name(&r.entry.package))))
    })
    .unwrap();
    assert_eq!(captures, 2);
    let mut s = Snapshot::load().unwrap();
    for row in s.book().entries() {
        assert!(row.scoped && row.source == 1);
        assert_eq!(s.receipt(row), catalog::name(&row.entry.package));
    }
    s.book_mut().rows[0].entry.flags ^= catalog::HIDDEN;
    s.save(true, false, false).unwrap();
    let mut s = Snapshot::load().unwrap();
    s.scope_with(|p| Ok(catalog::name(p) == b"org.a"), None, &mut |_| {
        panic!("unexpected recapture")
    })
    .unwrap();
    let s = Snapshot::load().unwrap();
    for row in s.book().entries() {
        assert_eq!(row.scoped, catalog::name(&row.entry.package) == b"org.a");
        assert_eq!(s.receipt(row).is_empty(), !row.scoped);
    }
    fs(|f| {
        let file = f.files.get_mut(SCOPE).unwrap();
        assert_eq!(&file[..4], b"AP02");
        file[49..51].copy_from_slice(&u16::MAX.to_le_bytes());
        let n = file.len() - 32;
        let sum = digest(&file[..n]);
        file[n..].copy_from_slice(&sum);
    });
    assert!(matches!(Snapshot::load(), Err(BAD)));
    let read_only = Snapshot::listing().unwrap();
    assert_ne!(read_only.issues, 0);
    assert!(read_only.book().entries().iter().all(|r| !r.scoped));
}

#[test]
fn native_republication_removes_only_the_attested_visible_copy() {
    use snapshot::Snapshot;
    fs(|s| *s = Fs::default());
    const SCOPE: &[u8] = b"/data/chaos/appmgr_scope.bin\0";
    const TARGET: &str = r#"{"package":"org.private","versionName":"2","versionCode":5,"fingerprint":"abcdef0123456789abcdef0123456789abcdef01","installedTimestamp":156,"extra":7}"#;
    const OTHER: &str = r#"{"package":"org.other","meta":["untouched"]}"#;
    let doc = |items: &str| format!(r#"{{"schema":19,"InstalledApps":[{items}],"custom":true}}"#);
    put(A, doc(TARGET).as_bytes());
    let mut s = Snapshot::load().unwrap();
    s.scope_with(|_| Ok(true), None, &mut |_| Ok(Some(bytes(b"receipt"))))
        .unwrap();
    let contents = |k: &[u8]| fs(|f| f.files[k].clone());
    let hidden = contents(B);
    let scope = contents(SCOPE);
    let stock = TARGET.replace("abcdef", "ABCDEF").replace(":156", ":0");
    let copy = doc(&format!("{OTHER},{stock}"));
    // Stock can change order, timestamp, case and whitespace. Its copy must
    // never replace the original hidden row or the active root metadata.
    put(A, copy.as_bytes());
    assert!(matches!(Snapshot::load(), Err(BAD)));
    assert_eq!(Snapshot::listing().unwrap().issues, catalog::DUPLICATE);
    let repair = || {
        Snapshot::load_verified(|row, proof| {
            assert_eq!(catalog::name(&row.entry.package), b"org.private");
            assert_eq!(proof, b"receipt");
            Ok(())
        })
    };
    assert!(matches!(
        Snapshot::load_verified(|_, _| Err(STALE)),
        Err(STALE)
    ));
    assert_eq!(contents(A), copy.as_bytes());
    fs(|f| f.fail_on = Some(A.to_vec()));
    assert!(repair().is_err());
    assert_eq!(contents(A), copy.as_bytes());
    let s = repair().unwrap();
    assert_eq!(s.book().count, 2);
    assert_eq!(contents(A), doc(OTHER).as_bytes());
    assert_eq!(contents(B), hidden);
    assert_eq!(contents(SCOPE), scope);
    assert!(s.book().rows[1].scoped && !s.book().rows[1].entry.hidden());
    for bad in [
        stock.replace("ABCDEF", "ABCDAA"),
        stock.replace("Code\":5", "Code\":6"),
        stock.replace("Name\":\"2", "Name\":\"3"),
        stock.replace("Code\":5", "Code\":5,\"versionCode\":5"),
        stock.replace("Code\":5", "Code\":5,\"locked\":true"),
        format!("{stock},{stock}"),
    ] {
        let visible = doc(&bad);
        put(A, visible.as_bytes());
        assert!(Snapshot::load_verified(|_, _| panic!("unexpected attestation")).is_err());
        assert_eq!(contents(A), visible.as_bytes());
        assert_eq!(contents(B), hidden);
    }
    put(A, copy.as_bytes());
    put(B, doc(&format!("{TARGET},{TARGET}")).as_bytes());
    assert!(repair().is_err());
    put(B, doc(TARGET).as_bytes());
    assert!(repair().is_err()); // missing the stock-hidden marker
    put(B, &hidden);
    let mut empty = b"AP02".to_vec();
    empty.extend_from_slice(&digest(&empty));
    put(SCOPE, &empty);
    assert!(repair().is_err());
    assert_eq!(contents(A), copy.as_bytes());
    assert_eq!(contents(B), hidden);
    fs(|s| assert!(s.handles.is_empty()));
}

#[test]
fn full_catalog_distinguishes_a_stock_mirror_from_a_65th_application() {
    use catalog::{Book, DUPLICATE, TRUNCATED};
    let items = (0..64)
        .map(|i| format!(r#"{{"package":"org.test{i}"}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let active = format!(r#"{{"InstalledApps":[{items}]}}"#);
    let mut book = Book::empty();
    for (index, issue) in [(63, DUPLICATE), (64, TRUNCATED)] {
        let hidden = format!(r#"{{"InstalledApps":[{{"package":"org.test{index}"}}]}}"#);
        assert_eq!(
            book.inspect([active.as_bytes(), hidden.as_bytes()]),
            Ok(issue)
        );
        assert_eq!(book.count, 64);
        assert!(book.read([active.as_bytes(), hidden.as_bytes()]).is_err());
    }
}

#[test]
fn inspection_isolates_incompatible_records_and_unreadable_sources() {
    use catalog::{INVALID_ACTIVE, INVALID_HIDDEN, INVALID_ROW};
    use snapshot::Snapshot;
    let valid = br#"{"InstalledApps":[{"package":"org.ok"}]}"#;
    let mixed = br#"{"InstalledApps":[null,{"package":"bad/id"},{"package":"org.one","locked":1},{"package":"org.two"},{"package":"org.x","package":"org.y"}]}"#;
    let padded = [b"\xef\xbb\xbf".as_slice(), valid, b"\0"].concat();
    let huge = vec![b' '; catalog::MAX_VIEW + 1];
    for (active, hidden, status, count) in [
        (mixed.as_slice(), catalog::EMPTY, INVALID_ROW, 2),
        (valid, b"", INVALID_HIDDEN, 1),
        (valid, b"not JSON", INVALID_HIDDEN, 1),
        (valid, &huge, INVALID_HIDDEN, 1),
        (b"{", valid, INVALID_ACTIVE, 1),
        (&padded, catalog::EMPTY, INVALID_ACTIVE, 1),
    ] {
        fs(|s| *s = Fs::default());
        put(A, active);
        put(B, hidden);
        assert!(Snapshot::load().is_err());
        let mut view = Snapshot::listing().unwrap();
        assert_eq!((view.issues, view.book().count), (status, count));
        if status == INVALID_ROW {
            assert_eq!(catalog::name(&view.book().rows[0].entry.package), b"org.one");
            assert!(view.book().rows[0].entry.locked());
            assert_eq!(catalog::name(&view.book().rows[1].entry.package), b"org.two");
        }
        assert_eq!(view.save(true, true, true), Err(-30));
        assert_eq!(view.prepare_uninstall(1), Err(-30));
        fs(|s| {
            assert_eq!(s.files[A], active);
            assert_eq!(s.files[B], hidden);
            assert!(s.handles.is_empty());
        });
    }
}

#[cfg(chaos_p65)]
#[test]
fn p65_rejects_unknown_scope_data_before_listing_or_publication() {
    setup();
    put(b"/data/chaos/appmgr_scope.bin\0", b"unknown policy data");

    assert!(snapshot::Snapshot::load().is_err());
    assert_ne!(snapshot::Snapshot::listing().unwrap().issues, 0);
    fs(|s| assert!(s.handles.is_empty()));
}

#[cfg(chaos_p65)]
#[test]
fn p65_catalog_transaction_uses_the_quickapp_paths_and_preserves_root_files() {
    let foreign = b"/data/apps.json\0";
    put(foreign, b"unrelated");
    put(A, b"active");
    put(B, b"hidden");
    put(EXTENSION_RECORD, b"old record");
    let original = journal::snapshot().unwrap();
    let mut plan = update();
    plan[5] = Some(bytes(b"managed"));
    journal::commit_with_record(&original, &plan, Some((b"old record", b"new record"))).unwrap();
    p67_storage::matches(A, b"all").unwrap();
    p67_storage::matches(B, b"none").unwrap();
    p67_storage::matches(EXTENSION_RECORD, b"new record").unwrap();
    p67_storage::matches(b"/data/chaos/appmgr_scope.bin\0", b"managed").unwrap();
    fs(|s| {
        assert_eq!(s.files[foreign.as_slice()], b"unrelated");
        assert_eq!(s.files.len(), 6);
        assert!(s.handles.is_empty());
    });
}

#[test]
fn pretty_printed_catalog_survives_one_interrupted_read() {
    let rows: Vec<_> = (0..17).map(|i| format!(r#"{{
        "package": "test.example.app{i}",
        "names": [{{"lang": "defaults", "value": "示例{i}"}}],
        "versionName": "1.0",
        "fingerprint": "010203040506070809101112131415161718191a",
        "icon": "{}",
        "standalone": true,
        "installedTimestamp": 0
    }}"#, "x".repeat(380))).collect();
    let data = format!("{{\n    \"InstalledApps\": [\n{}\n    ]\n}}", rows.join(",\n"));
    assert!(data.len() > 10240);
    put(A, data.as_bytes());
    fs(|s| s.fail_reads = 1);
    let snap = snapshot::Snapshot::listing().unwrap();
    assert_eq!(snap.issues, 0);
    assert_eq!(snap.book().count, 17);
    for (i, entry) in snap.book().entries().iter().enumerate() {
        assert_eq!(catalog::name(&entry.entry.name), format!("示例{i}").as_bytes());
        assert!(entry.signed);
    }
    fs(|s| s.fail_reads = 2);
    assert!(matches!(snapshot::Snapshot::listing(), Err(-5)));
    fs(|s| assert!(s.handles.is_empty()));
}

#[test]
fn interrupted_hide_publishes_destination_before_removing_source() {
    use snapshot::Snapshot;
    let original = br#"{"InstalledApps":[{"package":"com.test"}]}"#;
    put(A, original);
    let mut apps = Snapshot::load().unwrap();
    apps.book_mut().rows[0].entry.flags |= catalog::HIDDEN;
    fs(|s| s.interrupt_on = Some(A.to_vec()));
    assert!(std::panic::catch_unwind(|| apps.save(true, false, false)).is_err());
    fs(|s| {
        assert_eq!(s.files[A], original);
        assert!(s.files[B].windows(8).any(|p| p == b"com.test"));
    });
    assert!(!Snapshot::load().unwrap().book().rows[0].entry.hidden());
    fs(|s| assert!(!s.files.contains_key(B)));
}

#[test]
fn repair_framing_requires_two_valid_sources_and_keeps_unknown_fields() {
    use snapshot::Snapshot;
    let body = br#"{"InstalledApps":[{"package":"com.test","extras":{"flag":3}}]}"#;
    let dirty = [b"\xef\xbb\xbf".as_slice(), body, b"\0\0\n"].concat();
    put(A, &dirty);
    put(B, b"{\0");
    assert!(Snapshot::repair_framing().is_err());
    fs(|s| assert_eq!(s.files[A], dirty));
    put(B, b"{\"InstalledApps\":[]}\0");
    fs(|s| s.fail_on = Some(B.to_vec()));
    assert!(Snapshot::repair_framing().is_err());
    fs(|s| assert_eq!(s.files[A], dirty));
    assert_eq!(Snapshot::repair_framing().unwrap().book().count, 1);
    fs(|s| assert_eq!(s.files[A], body));
    put(A, b"{\"InstalledApps\":[]}\0garbage");
    assert!(Snapshot::repair_framing().is_err());
}
