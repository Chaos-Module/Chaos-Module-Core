// SPDX-License-Identifier: Apache-2.0
//! Run the target's actual storage and rollback code on a private in-memory VFS.
#![allow(dead_code, unnecessary_transmutes)]
#[path = "../core/src/platform/p67_health/codec.rs"]
mod codec;
#[path = "../core/src/platform/p67_health/storage.rs"]
mod storage;
include!("p67_storage_fixture.rs");
use storage::{load, matches, pair, patch, View};
fn write_pair(original: &[u8], clock: impl Fn() -> bool) -> Result<(), i32> {
    pair(
        View {
            path: b"detail\0",
            temp: b"d.tmp\0",
            original,
            next: b"new details",
        },
        View {
            path: b"history\0",
            temp: b"h.tmp\0",
            original: b"old",
            next: b"new history",
        },
        clock,
    )
}
fn clean() {
    fs(|s| {
        assert!(s.handles.is_empty());
        assert!(!s.files.keys().any(|p| p.ends_with(b".tmp\0")));
    })
}
#[test]
fn second_rename_failure_restores_or_removes_first() {
    put(b"history\0", b"old");
    for original in [&b""[..], b"old details"] {
        if !original.is_empty() {
            put(b"detail\0", original);
        }
        fs(|s| s.fail_rename = true);
        assert!(write_pair(original, || true).is_err());
        assert_eq!(&*load(b"detail\0", 48, true).unwrap(), original);
        matches(b"history\0", b"old").unwrap();
        clean();
    }
}
#[test]
fn cannot_publish_across_midnight_on_sync_failure_or_over_newer_record() {
    use std::cell::Cell;
    put(b"history\0", b"old");
    let allowed = Cell::new(true);
    assert_eq!(
        write_pair(&[], || allowed.replace(false)),
        Err(codec::STALE)
    );
    fs(|s| s.fail_sync = true);
    assert!(write_pair(&[], || true).is_err());
    put(b"detail\0", b"other");
    assert!(write_pair(&[], || true).is_err());
    matches(b"history\0", b"old").unwrap();
    matches(b"detail\0", b"other").unwrap();
    write_pair(b"other", || true).unwrap();
    matches(b"history\0", b"new history").unwrap();
    matches(b"detail\0", b"new details").unwrap();
    clean();
}
#[test]
fn repair_partial_write_while_refusing_to_revert_external_changes() {
    let name = b"db\0";
    let original = [32u8; 388];
    put(name, &original);
    assert!(load(name, 387, false).is_err());
    let mut expected = load(name, 388, false).unwrap();
    fs(|s| s.short = true);
    assert!(patch(name, &mut expected, 76, 0x789abcde).is_err());
    matches(name, &expected).unwrap();
    patch(name, &mut expected, 76, 0x20202020).unwrap();
    matches(name, &original).unwrap();
    put(name, &[35u8; 388]);
    assert_eq!(patch(name, &mut expected, 76, 2), Err(codec::STALE));
    matches(name, &[35u8; 388]).unwrap();
    clean();
}

#[test]
fn summary_updates_do_not_create_or_replace_a_timeline() {
    let publish = |original: &[u8], clock: &dyn Fn() -> bool| {
        pair(
            View {
                path: b"detail\0",
                temp: b"d.tmp\0",
                original,
                next: original,
            },
            View {
                path: b"history\0",
                temp: b"h.tmp\0",
                original: b"old",
                next: b"after",
            },
            clock,
        )
    };
    put(b"history\0", b"old");
    let at = std::cell::Cell::new(0);
    assert_eq!(
        publish(&[], &|| {
            at.set(at.get() + 1);
            at.get() < 3
        }),
        Err(codec::STALE)
    );
    matches(b"history\0", b"old").unwrap();
    matches(b"detail\0", &[]).unwrap();
    put(b"detail\0", b"untouched");
    assert_eq!(publish(&[], &|| true), Err(codec::STALE));
    publish(b"untouched", &|| true).unwrap();
    matches(b"history\0", b"after").unwrap();
    matches(b"detail\0", b"untouched").unwrap();
    clean();
}

#[test]
fn single_history_checks_newer_writes_and_rolls_back_after_publish() {
    use std::cell::Cell;
    let name = b"history\0";
    let publish = |original: &[u8], ready: &dyn Fn() -> Result<(), i32>| {
        storage::single(
            View {
                path: name,
                temp: b"h.tmp\0",
                original,
                next: b"new",
            },
            ready,
        )
    };
    for original in [&b""[..], b"old"] {
        if !original.is_empty() {
            put(name, original);
        }
        for action in [0, 1, 2] {
            fs(|s| {
                s.fail_sync = action == 0;
                s.fail_rename = action == 1;
            });
            let before = Cell::new(true);
            assert_eq!(
                publish(original, &|| if before.replace(false) {
                    Ok(())
                } else {
                    Err(-16)
                }),
                Err(if action == 2 { -16 } else { -5 })
            );
            matches(name, original).unwrap();
            clean();
        }
    }
    let before = Cell::new(true);
    assert_eq!(
        publish(b"old", &|| {
            if before.replace(false) {
                return Ok(());
            }
            put(name, b"external");
            Err(codec::STALE)
        }),
        Err(-117)
    );
    matches(name, b"external").unwrap();
    assert_eq!(publish(b"old", &|| Ok(())), Err(codec::STALE));
    publish(b"external", &|| Ok(())).unwrap();
    matches(name, b"new").unwrap();
    clean();
}
