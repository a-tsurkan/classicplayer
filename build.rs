// Finds libmpv: pkg-config where it works, otherwise the usual Homebrew / system prefixes.
fn main() {
    // Windows: application icon in the .exe.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("packaging/windows/classicplayer.ico");
        res.compile().expect("Windows resources");
    }
    println!("cargo:rerun-if-env-changed=MPV_LIB_DIR");
    if let Ok(dir) = std::env::var("MPV_LIB_DIR") {
        println!("cargo:rustc-link-search=native={dir}");
        return;
    }
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "macos" {
        // Homebrew's mpv.pc requires keg-only libarchive, so pkg-config often fails there.
        for dir in ["/opt/homebrew/lib", "/usr/local/lib"] {
            if std::path::Path::new(&format!("{dir}/libmpv.dylib")).exists() {
                println!("cargo:rustc-link-search=native={dir}");
            }
        }
        return;
    }
    if let Ok(output) = std::process::Command::new("pkg-config").args(["--libs-only-L", "mpv"]).output() {
        for flag in String::from_utf8_lossy(&output.stdout).split_whitespace() {
            if let Some(dir) = flag.strip_prefix("-L") {
                println!("cargo:rustc-link-search=native={dir}");
            }
        }
    }
}
