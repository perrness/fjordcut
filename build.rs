fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        windows_resources();
        return;
    }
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

// Reuse the PNGs in the app icon, including 32px for the Windows taskbar.
fn windows_resources() {
    use std::{env, fs, path::PathBuf, process::Command};
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=assets/Fjordcut.icns");
    let bytes = fs::read("assets/Fjordcut.icns").unwrap();
    let mut icon = vec![0, 0, 1, 0, 4, 0];
    let mut data = vec![];
    let mut block = &bytes[8..];
    while !block.is_empty() {
        let size = u32::from_be_bytes(block[4..8].try_into().unwrap()) as usize;
        if matches!(&block[..4], b"ic11" | b"ic12" | b"ic07" | b"ic08") {
            let png = &block[8..size];
            let width = png[19];
            if width == 64 {
                fs::write(dir.join("icon.png"), png).unwrap();
            }
            icon.extend([width, width, 0, 0, 1, 0, 32, 0]);
            icon.extend((png.len() as u32).to_le_bytes());
            icon.extend((70 + data.len() as u32).to_le_bytes());
            data.extend_from_slice(png);
        }
        block = &block[size..];
    }
    assert_eq!(icon.len(), 70);
    icon.extend(data);
    fs::write(dir.join("fjordcut.ico"), icon).unwrap();
    println!("cargo:rerun-if-changed=assets/Info.plist");
    let plist = fs::read_to_string("assets/Info.plist").unwrap();
    let key = plist
        .split_once("<key>SUPublicEDKey</key>")
        .unwrap()
        .1
        .trim_start()
        .strip_prefix("<string>")
        .unwrap()
        .split_once("</string>")
        .unwrap()
        .0;
    assert_eq!(key.len(), 44);
    println!("cargo:rustc-env=FJORDCUT_UPDATE_KEY={key}");
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let number = version.split('-').next().unwrap().replace('.', ",");
    fs::write(
        dir.join("fjordcut.rc"),
        format!(
            r#"1 ICON "fjordcut.ico"
1 VERSIONINFO
FILEVERSION {number},0
PRODUCTVERSION {number},0
FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904b0"
  BEGIN
   VALUE "FileDescription", "Fjordcut"
   VALUE "ProductName", "Fjordcut"
   VALUE "FileVersion", "{version}"
   VALUE "ProductVersion", "{version}"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x409, 1200
 END
END
"#
        ),
    )
    .unwrap();
    let (program, args, output) = if env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc" {
        ("rc.exe", &["/nologo", "fjordcut.rc"][..], "fjordcut.res")
    } else {
        (
            "x86_64-w64-mingw32-windres",
            &["fjordcut.rc", "-o", "fjordcut.o"][..],
            "fjordcut.o",
        )
    };
    let status = Command::new(program)
        .current_dir(&dir)
        .args(args)
        .status()
        .expect("Windows resource compiler");
    assert!(status.success());
    println!("cargo:rustc-link-arg-bins={}", dir.join(output).display());
}
