//! The GNU toolchain has no import library for `combase` and `ncrypt`. Its linker can also link with
//! the DLL itself.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let gnu = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "gnu");
    if !gnu || std::env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    let windows = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into());
    let out = std::env::var("OUT_DIR").unwrap();
    // Copies, because the linker would find other DLLs in System32 before its own libraries.
    for name in ["combase.dll", "ncrypt.dll"] {
        std::fs::copy(format!("{windows}\\System32\\{name}"), format!("{out}\\{name}")).unwrap();
    }
    println!("cargo:rustc-link-search=native={out}");
}
