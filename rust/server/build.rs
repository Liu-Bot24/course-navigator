fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-check-cfg=cfg(desktop_panel)");
    if std::env::var_os("CARGO_FEATURE_PICKER").is_none() {
        return;
    }
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => {
            println!("cargo:rerun-if-changed=src/desktop_transcript/ax.m");
            cc::Build::new()
                .file("src/desktop_transcript/ax.m")
                .flag("-fobjc-arc")
                .compile("course_transcript_ax");
            for framework in ["AppKit", "ApplicationServices", "Foundation"] {
                println!("cargo:rustc-link-lib=framework={framework}");
            }
        }
        Ok("windows") => {}
        _ => return,
    }
    println!("cargo:rustc-cfg=desktop_panel");
}
