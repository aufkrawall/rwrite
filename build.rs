//! Gives the executable its icon, version information and manifest.

use std::path::Path;

mod build_resources;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=build_resources.rs");
    println!("cargo:rerun-if-changed=assets/rwrite.ico");
    println!("cargo:rerun-if-changed=assets/rwrite.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out_dir = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let out_dir = Path::new(&out_dir);
    embed_resources(out_dir);
    provide_unused_libraries(out_dir);
}

fn embed_resources(out_dir: &Path) {
    let version = std::env::var("CARGO_PKG_VERSION").expect("set by cargo");
    let part = |name: &str| {
        let value = std::env::var(format!("CARGO_PKG_VERSION_{name}")).expect("set by cargo");
        value.parse().expect("version numbers up to 65535")
    };
    let resources = build_resources::resource_file(
        &std::fs::read("assets/rwrite.ico").expect("read the icon"),
        &std::fs::read("assets/rwrite.manifest").expect("read the manifest"),
        [part("MAJOR"), part("MINOR"), part("PATCH"), 0],
        &[
            ("CompanyName", "aufkrawall"),
            ("FileDescription", "rWrite"),
            ("FileVersion", &version),
            (
                "LegalCopyright",
                "Copyright (c) 2026 aufkrawall, MIT License",
            ),
            ("OriginalFilename", "rwrite.exe"),
            ("ProductName", "rWrite"),
            ("ProductVersion", &version),
        ],
    );
    let path = out_dir.join("rwrite.res");
    std::fs::write(&path, resources).expect("write the resources");
    println!("cargo:rustc-link-arg-bins={}", path.display());

    // Windows looks for libraries in the folder of the program first. The setup runs from a
    // download folder, so it may only load Windows' own.
    let through_mingw_linker = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    let prefix = if through_mingw_linker { "-Xlink=" } else { "" };
    println!("cargo:rustc-link-arg-bins={prefix}/dependentloadflag:0x800");
}

/// Some crates name these libraries although their functions come from elsewhere. Rust's
/// LLVM toolchain has no import libraries for them, so the linker gets empty ones.
fn provide_unused_libraries(out_dir: &Path) {
    if std::env::var("CARGO_CFG_TARGET_ABI").as_deref() != Ok("llvm") {
        return;
    }
    for name in ["advapi32", "gdi32", "shell32"] {
        std::fs::write(out_dir.join(format!("lib{name}.a")), "!<arch>\n").expect("write library");
    }
    println!("cargo:rustc-link-search=native={}", out_dir.display());
}
