// Embeds the app icon + version info into HueInvert.exe.
// Only runs when building *on* Windows (the resource compiler lives there); a
// `cargo check --target x86_64-pc-windows-msvc` from macOS/Linux skips it.
fn main() {
    println!("cargo:rerun-if-changed=assets/HueInvert.ico");
    #[cfg(windows)]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let mut res = winresource::WindowsResource::new();
            res.set_icon_with_id("assets/HueInvert.ico", "1");
            res.set("FileDescription", "HueInvert");
            res.set("ProductName", "HueInvert");
            res.set("LegalCopyright", "MIT License");
            res.compile().expect("failed to embed Windows resources");
        }
    }
}
