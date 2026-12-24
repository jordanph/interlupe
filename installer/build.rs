fn main() {
    println!("cargo:rerun-if-changed=src/disk.c");
    println!("cargo:rerun-if-changed=src/wifi.m");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // Give cargo run the same privacy descriptions as the packaged app.
        println!("cargo:rerun-if-changed=Info.plist");
        let plist = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Info.plist");
        println!(
            "cargo:rustc-link-arg=-Wl,-sectcreate,__TEXT,__info_plist,{}",
            plist.display()
        );
        println!("cargo:rustc-link-lib=framework=CoreLocation");
        cc::Build::new().file("src/disk.c").compile("disk");
        println!("cargo:rustc-link-lib=framework=IOKit");
        cc::Build::new()
            .file("src/wifi.m")
            .flag("-fobjc-arc")
            .compile("wifi_test");
        println!("cargo:rustc-link-lib=framework=CoreWLAN");
        println!("cargo:rustc-link-lib=framework=AVFoundation");
        println!("cargo:rustc-link-lib=framework=CoreMedia");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
}
