// SPDX-License-Identifier: Apache-2.0
#[path = "../core/src/platform/p67_display/theme/lvgl8_pixels.rs"]
mod pixels;
#[test]
fn padded_bgr_becomes_opaque_bgra_without_cross_row_bleeding() {
    let mut buf = [1, 2, 3, 4, 5, 6, 88, 99, 7, 8, 9, 10, 11, 12, 77, 66];
    pixels::pack(&mut buf, 2, 2, 3, 8, 0);
    assert_eq!(
        buf,
        [1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255]
    );
}
#[test]
fn indexed_runs_and_palette_are_preserved() {
    let mut buf = [0; 1032];
    let mut compressed = [127, 42].repeat(8);
    compressed.extend([8, 42, 0x84, 1, 2, 3, 0, 3, 4, 1, 0]);
    pixels::decode(&compressed, &mut buf).unwrap();
    pixels::pack(&mut buf, 3, 2, 1, 4, 1024);
    assert_eq!(buf[..1024], [42; 1024]);
    assert_eq!(buf[1024..1030], [1, 2, 3, 4, 4, 4]);
}
#[test]
fn malformed_runs_do_not_escape_destination() {
    for data in [
        &[0, 1][..],
        &[0x82, 1],
        &[3, 0],
        &[1, 0],
        &[2],
        &[0x80],
        &[2, 0, 1, 0],
    ] {
        let mut out = [13; 4];
        assert_eq!(pixels::decode(data, &mut out[1..3]), Err(-22));
        assert_eq!([out[0], out[3]], [13; 2]);
    }
}
#[test]
fn image_rules_require_an_exact_firmware_group_and_stem() {
    let rules: &[(&[u8], &[u8])] = &[
        (
            b"/resource/app/control_center/icon/disturb_open.bin",
            b"ctrl_disturb",
        ),
        (b"/resource/app/nfccard/ecc.bin", b"card_ecc"),
    ];
    assert_eq!(
        pixels::rule(b"S:/system/image/control_center/disturb_open.rle", rules),
        Some(0)
    );
    assert_eq!(
        pixels::rule(b"S:/system/image/nfccard/ecc.bin", rules),
        Some(1)
    );
    assert_eq!(
        pixels::rule(b"S:/system/image/control/disturb_open.rle", rules),
        None
    );
    assert_eq!(
        pixels::rule(b"S:/system/image/launcher/ecc.bin", rules),
        None
    );
    assert_eq!(
        pixels::rule(
            b"S:/system/image/control_center/disturb_open.bin.tmp",
            rules
        ),
        None
    );
}
