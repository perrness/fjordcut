fn main() {
    let mut build = cc::Build::new();
    if std::env::var_os("CARGO_FEATURE_UI_TEST").is_some() {
        build.define("FC_UI_TEST", None);
    }
    build
        .flag("-fobjc-arc")
        .flag("-fblocks")
        // Synchronous AVFoundation APIs run only on workers and let us support macOS 13.
        .flag("-Wno-deprecated-declarations")
        .flag("-mmacosx-version-min=13.0")
        .include("native");
    for file in ["assets", "scene", "compositor", "export", "player", "menu"] {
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
