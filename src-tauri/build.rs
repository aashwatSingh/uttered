fn main() {
    // Listing the commands makes Tauri refuse any that a window's capability
    // file does not allow.
    let commands: Vec<&'static str> = include_str!("commands.txt").split_whitespace().collect();
    let commands: &'static [&'static str] = Box::leak(commands.into_boxed_slice());
    println!("cargo:rerun-if-changed=commands.txt");
    let mut attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(commands));
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // One manifest for the app and for the test programs: without it the
        // tests cannot load version 6 of the common controls and do not start.
        attributes = attributes
            .windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest());
        let manifest = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap())
            .join("windows-app-manifest.xml");
        println!("cargo:rerun-if-changed=windows-app-manifest.xml");
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
            println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
        }
    }
    tauri_build::try_build(attributes).expect("tauri build script failed");
}
