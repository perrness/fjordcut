fn main() {
    let mut build = cc::Build::new();
    if std::env::var_os("CARGO_FEATURE_UI_TEST").is_some() {
        build.define("FC_UI_TEST", None);
    }
    // Only packaged apps have a framework and can replace their bundle.
    println!("cargo:rerun-if-env-changed=FJORDCUT_SPARKLE_DIR");
    if let Ok(dir) = std::env::var("FJORDCUT_SPARKLE_DIR") {
        build.define("FC_SPARKLE", None).flag(format!("-F{dir}"));
        println!("cargo:rustc-link-search=framework={dir}");
        println!("cargo:rustc-link-lib=framework=Sparkle");
        println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
    }
    build
        .flag("-fobjc-arc")
        .flag("-fblocks")
        // Synchronous AVFoundation APIs run only on workers and let us support macOS 13.
        .flag("-Wno-deprecated-declarations")
        .flag("-mmacosx-version-min=13.0")
        .include("native");
    for file in [
        "assets",
        "scene",
        "compositor",
        "export",
        "player",
        "menu",
        "updates",
    ] {
        build.file(format!("native/{file}.m"));
    }
    build.compile("fjord_av");
    for f in [
        "Foundation",
        "AppKit",
        "AVFoundation",
        "CoreMedia",
        "CoreVideo",
        "CoreGraphics",
        "CoreImage",
        "CoreText",
        "ImageIO",
        "Metal",
        "QuartzCore",
        "VideoToolbox",
        "Vision",
        "UniformTypeIdentifiers",
    ] {
        println!("cargo:rustc-link-lib=framework={f}");
    }
    println!("cargo:rustc-link-lib=objc");
    println!("cargo:rerun-if-changed=native");
}
