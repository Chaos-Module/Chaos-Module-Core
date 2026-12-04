use std::{env, fs, path::PathBuf, time::{SystemTime, UNIX_EPOCH}};

fn date(epoch: u64) -> String {
    let mut days = epoch / 86_400;
    let mut year = 1970u32;
    let leap = |y: u32| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    loop {
        let length = if leap(year) { 366 } else { 365 };
        if days < length { break; }
        days -= length;
        year += 1;
    }
    let months = [31, if leap(year) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut month = 0;
    while days >= months[month] { days -= months[month]; month += 1; }
    format!("{year:04}-{:02}-{:02}", month + 1, days + 1)
}

fn main() {
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=Cargo.toml");
    let epoch = match env::var("SOURCE_DATE_EPOCH") {
        Ok(value) => value.parse::<u64>().expect("SOURCE_DATE_EPOCH must be non-negative Unix seconds"),
        Err(env::VarError::NotPresent) => SystemTime::now().duration_since(UNIX_EPOCH).expect("host clock before epoch").as_secs(),
        Err(error) => panic!("invalid SOURCE_DATE_EPOCH: {error}"),
    };
    assert!(epoch <= 253402300799, "build timestamp outside supported calendar");
    let source = format!("pub const BUILD_DATE: &[u8] = b\"{}\\0\";\npub const BUILD_EPOCH: u64 = {};\n", date(epoch), epoch);
    fs::write(PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("build_info.rs"), source).unwrap();
}

#[cfg(test)]
mod tests {
    #[test]
    fn calendar_handles_epoch_leap_day_and_century() {
        assert_eq!(super::date(0), "1970-01-01");
        assert_eq!(super::date(951782400), "2000-02-29");
        assert_eq!(super::date(4107542400), "2100-03-01");
    }
}
