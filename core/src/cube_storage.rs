//! One-way upgrade of the old flat Cube layout. Only the normal intake
//! verifier can authorize loading. Migration never executes or unlinks images.
use super::*;
use chaos_sdk::{DirectoryEntry, ENTRY_FILE};

const ROOT: &[u8] = b"/data/chaos/";
const MAX_ARTIFACT: usize = 4 * 1024 * 1024;
type Path = [u8; 144];

fn path(parts: &[&[u8]]) -> Path {
    // Parts are bounded by the approved 31-byte ID and 97-byte dirent.
    let mut out = [0; 144];
    let mut offset = 0;
    for part in parts {
        out[offset..offset + part.len()].copy_from_slice(part);
        offset += part.len();
    }
    out
}

fn old(package: &ApprovedPackage, suffix: &[u8]) -> Path {
    path(&[ROOT, b"cube-", &package.id[..package.id.len() - 1], suffix])
}

fn move_if_absent(source: &[u8], dest: &[u8]) -> bool {
    match request_state(dest) {
        Some(true) => true,
        Some(false) => match request_state(source) {
            Some(false) => true,
            Some(true) => rename_path(source, dest),
            None => false,
        },
        None => false,
    }
}

pub(super) fn prepare(p: &ApprovedPackage, slot: &mut WorkerSlot) {
    if !ensure_directory(b"/data/cube\0") || !ensure_directory(p.data_directory) {
        return;
    }
    // A failed switch migration must never turn a disabled module back on.
    if !move_if_absent(&old(p, b".enabled"), p.enabled_path) {
        return;
    }
    slot.enabled = desired_enabled(p);
    move_if_absent(&old(p, b".state"), p.status);
    // A result is scoped to one boot, as in the flat layout.
    unlink_if_present(p.load_result);
    let previous_result = old(p, b".load.state");
    if request_state(&previous_result) == Some(true) {
        let retired = path(&[
            &p.data_directory[..p.data_directory.len() - 1],
            b"/previous.load.state",
        ]);
        move_if_absent(&previous_result, &retired);
    }
    if p.detached() && p.archive.size == 0 {
        // This target has only ever used authenticated A/B deployments.
        slot.storage_ready = true;
        return;
    }
    let archive = old(p, b".cube");
    let folder = &p.data_directory[..p.data_directory.len() - 1];
    let file = &p.module_path[folder.len() + 1..p.module_path.len() - 1];
    let image = path(&[ROOT, b"cube-", &p.id[..p.id.len() - 1], b"-", file]);
    if request_state(p.module_path) == Some(false)
        && verify_file(&image, &p.module, None).is_ok()
        && !rename_path(&image, p.module_path)
    {
        return;
    }
    if request_state(p.published) == Some(false) && request_state(&archive) == Some(true) {
        // Only the currently approved bytes can be loaded. A formerly
        // catalogued archive can be replaced atomically by a verified bundle.
        if (verify_file(&archive, &p.archive, None).is_ok()
            || previous_digest(p).is_some_and(|hash| matches_digest(&archive, &hash)))
            && !rename_path(&archive, p.published)
        {
            return;
        }
    }
    slot.deployed =
        request_state(p.published) == Some(true) && request_state(p.module_path) == Some(true);
    let bundled = p
        .bundled
        .is_some_and(|asset| request_state(asset()) == Some(true));
    // Little has no installer archive. A successful phone install records
    // enabled=1. Re-open its deployment through start_enable and the normal
    // digest/ABI checks. A missing switch never enables an unbundled Cube.
    slot.auto = slot.enabled == Some(true) && (bundled || slot.deployed);
    // A closed module remains listed after a version upgrade. Never restore
    // a deleted module (which has no archive) or run a closed one.
    if bundled
        && slot.enabled == Some(false)
        && !slot.deployed
        && request_state(p.published) == Some(true)
    {
        let _ = stage_bundle(p, slot);
    }
    slot.storage_ready = true;
}

fn digest(hex: &[u8]) -> Option<[u8; 32]> {
    fn digit(value: u8) -> Option<u8> {
        match value {
            b'0'..=b'9' => Some(value - b'0'),
            b'a'..=b'f' => Some(value - b'a' + 10),
            _ => None,
        }
    }
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0; 32];
    for (byte, pair) in out.iter_mut().zip(hex.chunks_exact(2)) {
        *byte = digit(pair[0])? * 16 + digit(pair[1])?;
    }
    Some(out)
}

// The old catalog identifies archives worth preserving, never executable trust.
fn previous_digest(p: &ApprovedPackage) -> Option<[u8; 32]> {
    let fd = open(CATALOG_PATH, READ);
    if fd < 0 {
        return None;
    }
    let result = (|| {
        let mut line = [0; 128];
        let mut used = 0;
        let mut chunk = [0; 256];
        let mut header = true;
        for _ in 0..128 {
            let count = unsafe { platform::fs_read(fd, chunk.as_mut_ptr().cast(), 256) };
            if !(1..=256).contains(&count) {
                return None;
            }
            for &byte in &chunk[..count as usize] {
                if byte != b'\n' {
                    *line.get_mut(used)? = byte;
                    used += 1;
                    continue;
                }
                let row = &line[..used];
                if header {
                    if CATALOG.split(|&b| b == b'\n').next()? != row {
                        return None;
                    }
                    header = false;
                } else if let Some(hash) = row
                    .strip_prefix(&p.id[..p.id.len() - 1])
                    .and_then(|s| s.strip_prefix(b" "))
                {
                    return digest(hash);
                }
                used = 0;
            }
        }
        None
    })();
    close(fd).ok()?;
    result
}

fn matches_digest(source: &[u8], expected: &[u8; 32]) -> bool {
    let fd = open(source, READ);
    if fd < 0 {
        return false;
    }
    let mut hash = Sha256::new();
    let mut buf = [0; 512];
    let mut total = 0;
    let ok = loop {
        let count = unsafe { platform::fs_read(fd, buf.as_mut_ptr().cast(), 512) };
        if count == 0 {
            break total != 0 && hash.finalize()[..] == expected[..];
        }
        if !(1..=512).contains(&count) {
            break false;
        }
        total += count as usize;
        if total > MAX_ARTIFACT {
            break false;
        }
        hash.update(&buf[..count as usize]);
    };
    close(fd).is_ok() && ok
}

fn collect_image(entry: &DirectoryEntry, slots: &[WorkerSlot]) -> bool {
    if entry.kind != ENTRY_FILE {
        return false;
    }
    let Some(name) = entry.name_bytes() else {
        return false;
    };
    let Some(rest) = name.strip_prefix(b"cube-") else {
        return false;
    };
    let Some(split) = rest.iter().rposition(|&b| b == b'-') else {
        return false;
    };
    let (id, file) = (&rest[..split], &rest[split + 1..]);
    let Some((p, _)) = APPROVED_PACKAGES
        .iter()
        .zip(slots)
        .find(|(p, slot)| slot.storage_ready && id == &p.id[..p.id.len() - 1])
    else {
        return false;
    };
    let suffix: &[u8] = if cfg!(chaos_lvgl8) { b".n67b" } else { b".ko" };
    let Some(expected) = file.strip_suffix(suffix).and_then(digest) else {
        return false;
    };
    let source = path(&[ROOT, name]);
    let dest = path(&[&p.data_directory[..p.data_directory.len() - 1], b"/", file]);
    request_state(&dest) == Some(false)
        && matches_digest(&source, &expected)
        && rename_path(&source, &dest)
}

pub(super) fn collect_legacy_images(slots: &[WorkerSlot]) {
    let mut offset = 0;
    let mut rows = [DirectoryEntry::EMPTY; 4];
    for _ in 0..128 {
        let Ok(count) = platform::directory::legacy_chaos_entries(offset, &mut rows) else {
            return;
        };
        for row in &rows[..count] {
            if !collect_image(row, slots) {
                offset += 1;
            }
        }
        if count < rows.len() {
            return;
        }
    }
}
