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

fn timestamp(epoch: u64) -> String {
    // Match the user's Asia/Shanghai timezone and the device header clock.
    let local=epoch.checked_add(8*3600).expect("build timestamp overflow");
    assert!(local<=253402300799,"build timestamp outside supported calendar");
    format!("{} {:02}:{:02}",date(local),(local%86400)/3600,(local%3600)/60)
}

fn main() {
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    println!("cargo:rerun-if-env-changed=CHAOS_ASSET_DIR");
    println!("cargo:rerun-if-env-changed=CHAOS_BINDINGS_DIR");
    println!("cargo:rerun-if-env-changed=CHAOS_UI_ABI");
    println!("cargo:rerun-if-env-changed=CHAOS_CUBE_APPROVALS");
    if let Ok(path) = env::var("CHAOS_CUBE_APPROVALS") {
        println!("cargo:rerun-if-changed={path}");
    }
    println!("cargo:rustc-check-cfg=cfg(chaos_manual_entry)");
    println!("cargo:rustc-check-cfg=cfg(chaos_target_generated)");
    println!("cargo:rustc-check-cfg=cfg(chaos_application_service)");
    println!("cargo:rustc-check-cfg=cfg(chaos_connect_plugin)");
    println!("cargo:rustc-check-cfg=cfg(chaos_scoped_files)");
    println!("cargo:rustc-check-cfg=cfg(chaos_n67)");
    println!("cargo:rustc-check-cfg=cfg(chaos_n67_scoped_files)");
    println!("cargo:rustc-check-cfg=cfg(chaos_log_mask)");
    println!("cargo:rustc-check-cfg=cfg(chaos_lvgl8)");
    println!("cargo:rerun-if-env-changed=CHAOS_NATIVE_LAYOUT");
    println!("cargo:rustc-check-cfg=cfg(chaos_p67_v4)");
    println!("cargo:rustc-check-cfg=cfg(chaos_p65)");
    println!("cargo:rustc-check-cfg=cfg(chaos_elf_entry)");
    println!("cargo:rustc-check-cfg=cfg(chaos_surface_services)");
    match env::var("CHAOS_NATIVE_LAYOUT").as_deref() {
        Ok("p67_v4") => println!("cargo:rustc-cfg=chaos_p67_v4"),
        Ok("standard") | Err(env::VarError::NotPresent) => (),
        _ => panic!("unsupported native ABI layout"),
    }
    if let Ok(directory) = env::var("CHAOS_BINDINGS_DIR") {
        println!("cargo:rustc-cfg=chaos_target_generated");
        let symbols = fs::read_to_string(PathBuf::from(&directory).join("symbols.rs"))
            .expect("read generated target bindings");
        let n67 = symbols.lines().any(|l|
            l == r#"pub const TARGET_ID: &str = "n67-3.1.190";"#);
        // SAR and durable storage are independent of the P67 application services.
        if n67 || symbols.lines().any(|l| matches!(l,
            r#"pub const TARGET_ID: &str = "p67-3.101.043";"# |
            r#"pub const TARGET_ID: &str = "p65-3.100.031";"#)) {
            println!("cargo:rustc-cfg=chaos_connect_plugin");
        }
        // The optional scene/Cube host tail depends on the exact launcher
        // and display ABI, independently of the LVGL major version.
        if symbols.lines().any(|l| matches!(l,
            r#"pub const TARGET_ID: &str = "p67-3.101.043";"# |
            r#"pub const TARGET_ID: &str = "p67-4.103.053";"#)) {
            println!("cargo:rustc-cfg=chaos_surface_services");
        }
        if symbols.lines().any(|l| l == r#"pub const TARGET_ID: &str = "p65-3.100.031";"#) {
            println!("cargo:rustc-cfg=chaos_p65");
            println!("cargo:rustc-cfg=chaos_elf_entry");
            println!("cargo:rustc-cfg=chaos_log_mask");
            println!("cargo:rustc-cfg=chaos_scoped_files");
        }
        if symbols.lines().any(|l| l == r#"pub const TARGET_ID: &str = "p67-3.101.043";"#) {
            println!("cargo:rustc-cfg=chaos_application_service");
            println!("cargo:rustc-cfg=chaos_log_mask");
            println!("cargo:rustc-cfg=chaos_scoped_files");
        }
        if n67 {
            println!("cargo:rustc-cfg=chaos_n67");
            // N67 v1.0 host extension: scoped cache/log cleanup is shared with
            // the existing Cube and uses only the already-bound VFS reads.
            println!("cargo:rustc-cfg=chaos_n67_scoped_files");
        }
        if symbols.lines().any(|l| l == r#"pub const TARGET_ID: &str = "p67-4.103.053";"#) {
            println!("cargo:rustc-cfg=chaos_scoped_files");
            println!("cargo:rustc-cfg=chaos_log_mask");
        }
        for name in ["symbols.rs", "identity.rs"] {
            println!("cargo:rerun-if-changed={directory}/{name}");
        }
    }
    if env::var("CHAOS_UI_ABI").as_deref() == Ok("lvgl8") {
        println!("cargo:rustc-cfg=chaos_lvgl8");
    }
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=Cargo.toml");
    let epoch = match env::var("SOURCE_DATE_EPOCH") {
        Ok(value) => value.parse::<u64>().expect("SOURCE_DATE_EPOCH must be non-negative Unix seconds"),
        Err(env::VarError::NotPresent) => SystemTime::now().duration_since(UNIX_EPOCH).expect("host clock before epoch").as_secs(),
        Err(error) => panic!("invalid SOURCE_DATE_EPOCH: {error}"),
    };
    assert!(epoch <= 253402300799, "build timestamp outside supported calendar");
    let source = format!("pub const BUILD_TIME: &[u8] = b\"{}\\0\";\npub const BUILD_EPOCH: u64 = {};\n", timestamp(epoch), epoch);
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
    #[test]
    fn build_time_has_minutes_and_handles_local_date_rollover() {
        assert_eq!(super::timestamp(0),"1970-01-01 08:00");
        assert_eq!(super::timestamp(1735689599),"2025-01-01 07:59");
        assert_eq!(super::timestamp(1735689600),"2025-01-01 08:00");
    }
}
