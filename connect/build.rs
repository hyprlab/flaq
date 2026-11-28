//! The console's icons come from the server's own list (server/flaq/icons.py),
//! so both consoles draw the same ones from one place: each line there reads
//! `"name": '<path .../>',`.

use std::fmt::Write;

fn main() {
    let source = concat!(env!("CARGO_MANIFEST_DIR"), "/../server/flaq/icons.py");
    println!("cargo:rerun-if-changed={source}");
    let text = std::fs::read_to_string(source).expect("server/flaq/icons.py, the icons");
    let mut out = String::from("pub const ICONS: &[(&str, &str)] = &[\n");
    for line in text.lines().map(str::trim) {
        let Some(rest) = line.strip_prefix('"') else { continue };
        let Some((name, rest)) = rest.split_once("\": '") else { continue };
        let Some(svg) = rest.strip_suffix("',") else { continue };
        writeln!(out, "    ({name:?}, {svg:?}),").unwrap();
    }
    out.push_str("];\n");
    let dest = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("icons.rs");
    std::fs::write(dest, out).expect("writing the icons");
}
