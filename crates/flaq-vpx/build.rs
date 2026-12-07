//! Builds libvpx's VP8 and VP9 decoders from the C source in libvpx/, in
//! plain C with no assembly, so it builds the same on Linux and Windows with
//! nothing but a C compiler. Every global symbol takes a prefix
//! (generated/vpx_rename.h), so another libvpx can link beside it.

use std::path::PathBuf;

fn main() {
    let here = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let vpx = here.join("libvpx");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let unix = if std::env::var("CARGO_CFG_TARGET_FAMILY").as_deref() == Ok("unix") { "1" } else { "0" };
    let config = std::fs::read_to_string(vpx.join("generated/vpx_config.h.in"))
        .unwrap()
        .replace("@INLINE@", if msvc { "__inline" } else { "inline" })
        .replace("@UNIX@", unix)
        .replace("@MSVC@", if msvc { "1" } else { "0" });
    std::fs::write(out.join("vpx_config.h"), config).unwrap();
    let sources = std::fs::read_to_string(vpx.join("sources.txt")).unwrap();
    let rename = vpx.join("generated/vpx_rename.h").display().to_string();
    let mut build = cc::Build::new();
    build
        .include(&out)
        .include(vpx.join("generated"))
        .include(&vpx)
        .files(sources.lines().filter(|l| !l.is_empty()).map(|l| vpx.join(l)))
        .file(here.join("shim.c"))
        .flag(if msvc { format!("/FI{rename}") } else { format!("-include{rename}") })
        .define("NDEBUG", None)
        // Decoding is too slow unoptimized, even in a debug build.
        .opt_level(2)
        .warnings(false);
    build.compile("vpx");
    println!("cargo:rerun-if-changed=libvpx");
    println!("cargo:rerun-if-changed=shim.c");
}
