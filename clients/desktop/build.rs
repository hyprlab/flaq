//! On Windows, gives flaq.exe its icon and the version details that
//! Explorer, the taskbar and installers read.

fn main() {
    println!("cargo:rerun-if-changed=packaging/windows/flaq.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("packaging/windows/flaq.ico")
            .set("ProductName", "Flaq")
            .set("FileDescription", "Flaq")
            .set("CompanyName", "Hyprlab");
        res.compile().expect("the Windows resources compile");
    }
}
