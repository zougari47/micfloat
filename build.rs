//! Puts the manifest into the program for Windows. For every other system this
//! does nothing.

use std::env;

const MANIFEST: &str = "packaging/windows/micfloat.manifest";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // These are about the system that the program is built for. Only the
    // linker of Microsoft knows the arguments below.
    let target = |name: &str| env::var(name).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") != "windows" || target("CARGO_CFG_TARGET_ENV") != "msvc" {
        return;
    }
    println!("cargo:rerun-if-changed={MANIFEST}");
    let folder = env::var("CARGO_MANIFEST_DIR").expect("cargo names the folder");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{folder}/{MANIFEST}");
    // The manifest says itself that no administrator is needed.
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");
}
