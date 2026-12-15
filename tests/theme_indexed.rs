#[path = "../core/src/platform/p67_display/theme/indexed.rs"]
mod indexed;

fn check(data: &[u8], expected: usize) -> Result<(), i32> {
    indexed::validate(data.len(), expected, |i, out| {
        out.copy_from_slice(&data[i..i + out.len()]);
        Ok(())
    })
}
fn record(data: &[u8], expected: u32) -> Vec<u8> {
    let mut b = vec![0; 12];
    for word in [1, data.len() as u32, expected] { b.extend(word.to_le_bytes()); }
    b.extend(data);
    b
}

#[test]
fn bounded_runs_across_reads() {
    let mut r = [127, 1].repeat(127);
    r.extend([0x84, 1, 2, 3, 4, 2, 5]);
    let n = 127 * 127 + 6;
    let good = record(&r, n);
    assert!(check(&good, n as usize).is_ok());
    assert!(check(&good, n as usize + 1).is_err());
    assert!(check(&good[..good.len()-1], n as usize).is_err());
    assert_eq!(indexed::validate(good.len(), n as usize, |_,_| Err(-5)), Err(-5));
    for bad in [&[0,0][..], &[0x82,1], &[3,0], &[1,0], &[2], &[0x80]] {
        assert!(check(&record(bad,2), 2).is_err());
    }
}
