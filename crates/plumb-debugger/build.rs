//! Sets `cfg(plugin)` for the one target the plugin runs on, and compiles the C++ shim that catches
//! VM errors around a test run (`src/guard.cpp`).

fn main() {
    println!("cargo::rustc-check-cfg=cfg(plugin)");
    println!("cargo:rerun-if-changed=src/guard.cpp");
    let target = std::env::var("TARGET").unwrap_or_default();
    if target == "i686-pc-windows-msvc" {
        println!("cargo:rustc-cfg=plugin");
        cc::Build::new()
            .cpp(true)
            .file("src/guard.cpp")
            .flag("/EHsc")
            .static_crt(true)
            .compile("plumb_guard");
    }
}
