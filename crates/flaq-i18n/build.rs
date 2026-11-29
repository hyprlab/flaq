//! Builds every translation in locale/ (locale/<lang>/LC_MESSAGES/<domain>.po)
//! into the binary, so the apps carry their languages with no files beside them.

use std::fmt::Write;
use std::path::Path;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locale");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut found = Vec::new();
    if let Ok(langs) = std::fs::read_dir(&root) {
        for lang in langs.flatten().filter(|e| e.path().is_dir()) {
            let dir = lang.path().join("LC_MESSAGES");
            println!("cargo:rerun-if-changed={}", dir.display());
            for po in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let path = po.path();
                if path.extension().is_some_and(|e| e == "po") {
                    println!("cargo:rerun-if-changed={}", path.display());
                    let domain = path.file_stem().unwrap().to_string_lossy().into_owned();
                    found.push((domain, lang.file_name().to_string_lossy().into_owned(), path));
                }
            }
        }
    }
    found.sort();
    let mut out = String::from("pub static CATALOGS: &[(&str, &str, &str)] = &[\n");
    for (domain, lang, path) in found {
        let path = path.canonicalize().unwrap();
        writeln!(out, "    ({domain:?}, {lang:?}, include_str!({:?})),", path.display().to_string()).unwrap();
    }
    out.push_str("];\n");
    let dest = Path::new(&std::env::var("OUT_DIR").unwrap()).join("catalogs.rs");
    std::fs::write(dest, out).unwrap();
}
