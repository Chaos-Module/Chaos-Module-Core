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
const A: &[u8] = b"/data/apps.json\0";
const B: &[u8] = b"/data/apps.json_hide\0";
const MODE: &[u8] = b"/data/chaos/appmgr_apply.cfg\0";
fn bytes(data: &[u8]) -> journal::Bytes {
    let mut out = journal::Bytes::zeroed(data.len()).unwrap();
    out.copy_from_slice(data);
    out
}
fn update() -> [Option<journal::Bytes>; 5] {
    [
        Some(bytes(b"all")),
        Some(bytes(b"none")),
        None,
        None,
        Some(bytes(b"21")),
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
