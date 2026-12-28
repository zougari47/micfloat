//! Puts the manifest and the icon into the program for Windows. For every other
//! system this does nothing.

use std::path::Path;
use std::{env, fs};

const MANIFEST: &str = "packaging/windows/micfloat.manifest";
const ICON: &str = "packaging/windows/micfloat.ico";

/// The kinds of a resource, as Windows numbers them: one picture of an icon,
/// and the list of the pictures.
const PICTURE: u16 = 3;
const LIST: u16 = 14;
/// The number of the icon. `src/windows/mod.rs` asks for it.
const THE_ICON: u16 = 1;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // These are about the system that the program is built for. Only the
    // linker of Microsoft knows the arguments below.
    let target = |name: &str| env::var(name).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") != "windows" || target("CARGO_CFG_TARGET_ENV") != "msvc" {
        return;
    }
    println!("cargo:rerun-if-changed={MANIFEST}");
    println!("cargo:rerun-if-changed={ICON}");
    let folder = env::var("CARGO_MANIFEST_DIR").expect("cargo names the folder");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{folder}/{MANIFEST}");
    // The manifest says itself that no administrator is needed.
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");

    let icon = fs::read(ICON).expect("the icon is there");
    let out = env::var("OUT_DIR").expect("cargo names the folder for results");
    let resources = Path::new(&out).join("icon.res");
    fs::write(&resources, icon_resources(&icon)).expect("the result can be written");
    println!("cargo:rustc-link-arg-bins={}", resources.display());
}

/// An icon file as the resources that the linker takes. The two are almost
/// the same: in a program each picture is a resource of its own, and the list
/// has the number of the picture where the file has its place.
fn icon_resources(icon: &[u8]) -> Vec<u8> {
    let number = |at: usize| u32::from_le_bytes(icon[at..at + 4].try_into().unwrap()) as usize;
    let count = u16::from_le_bytes([icon[4], icon[5]]);
    let mut list = icon[..6].to_vec();
    // Such a file starts with an empty resource.
    let mut resources = resource(0, 0, &[]);
    for picture in 1..=count {
        let entry = 6 + 16 * (usize::from(picture) - 1);
        let (length, place) = (number(entry + 8), number(entry + 12));
        list.extend(&icon[entry..entry + 12]);
        list.extend(picture.to_le_bytes());
        resources.extend(resource(PICTURE, picture, &icon[place..place + length]));
    }
    resources.extend(resource(LIST, THE_ICON, &list));
    resources
}

/// One resource with its header, filled up to a multiple of four bytes.
fn resource(kind: u16, name: u16, data: &[u8]) -> Vec<u8> {
    const HEADER: u32 = 32;
    let mut bytes = Vec::new();
    bytes.extend((data.len() as u32).to_le_bytes());
    bytes.extend(HEADER.to_le_bytes());
    // A number in the place of a name comes after this mark.
    for part in [0xffff, kind, 0xffff, name] {
        bytes.extend(part.to_le_bytes());
    }
    // Versions, flags and the language, which nobody reads.
    bytes.extend([0; 16]);
    bytes.extend(data);
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    bytes
}
