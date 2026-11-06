//! Compiles the C++ shim that catches VM errors around a test run (`src/guard.cpp`).

fn main() {
    println!("cargo:rerun-if-changed=src/guard.cpp");
    let target = std::env::var("TARGET").unwrap_or_default();
    if target == "i686-pc-windows-msvc" {
        cc::Build::new()
            .cpp(true)
            .file("src/guard.cpp")
            .flag("/EHsc")
            .static_crt(true)
            .compile("plumb_guard");
    }
}
