//! Build script: embeds the app icon and version information into the
//! Windows executable. Does nothing for other targets.
//!
//! On Windows this needs the resource compiler (`rc.exe`) from the Windows
//! SDK, which also provides the `fxc.exe` shader compiler GPUI requires.

fn main() {
    println!("cargo:rerun-if-changed=packaging/windows/lega.ico");

    // `cfg!(windows)` would describe the host, so check the actual target.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("packaging/windows/lega.ico")
        .set("ProductName", "Lega")
        .set("FileDescription", "Lega")
        .set("OriginalFilename", "Lega.exe")
        .set(
            "LegalCopyright",
            "Copyright 2026 Alfatta Rezqa Winnersyah. Apache-2.0.",
        );
    if let Err(err) = resource.compile() {
        panic!("failed to embed the Windows resources: {err}");
    }
}
