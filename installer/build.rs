fn main() {
    println!("cargo:rerun-if-changed=src/disk.c");
    println!("cargo:rerun-if-changed=src/wifi.m");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        cc::Build::new().file("src/disk.c").compile("disk");
        println!("cargo:rustc-link-lib=framework=IOKit");
        cc::Build::new()
            .file("src/wifi.m")
            .flag("-fobjc-arc")
            .compile("wifi_test");
        println!("cargo:rustc-link-lib=framework=CoreWLAN");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
}
