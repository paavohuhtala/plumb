//! Sets `cfg(plugin)` for the one target the plugin runs on, compiles the C++ shim that catches
//! VM errors around a test run (`src/guard.cpp`), and reads the mimalloc option indices the
//! allocator patch sets from the header mimalloc is built from, since `libmimalloc-sys` doesn't
//! export them all.

use std::path::Path;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(plugin)");
    println!("cargo:rerun-if-changed=src/guard.cpp");
    println!("cargo:rerun-if-env-changed=DEP_MIMALLOC_INCLUDE_DIR");
    let target = std::env::var("TARGET").unwrap_or_default();
    if target == "i686-pc-windows-msvc" {
        println!("cargo:rustc-cfg=plugin");
        cc::Build::new()
            .cpp(true)
            .file("src/guard.cpp")
            .flag("/EHsc")
            .static_crt(true)
            .compile("plumb_guard");
        let include = std::env::var("DEP_MIMALLOC_INCLUDE_DIR").expect("libmimalloc-sys exports its include folder");
        let header = Path::new(&include).join("mimalloc.h");
        println!("cargo:rerun-if-changed={}", header.display());
        let text = std::fs::read_to_string(&header).expect("mimalloc.h");
        let arena_reserve = option_index(&text, "mi_option_arena_reserve");
        let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("mimalloc_options.rs");
        std::fs::write(
            out,
            format!("const MI_OPTION_ARENA_RESERVE: libmimalloc_sys::mi_option_t = {arena_reserve};\n"),
        )
        .unwrap();
    }
}

/// The value of `name` in `mi_option_t`, counting its enumerators from 0.
fn option_index(header: &str, name: &str) -> i32 {
    let start = header
        .find("typedef enum mi_option_e {")
        .expect("mi_option_t in mimalloc.h");
    let body = &header[start..];
    let body = &body[body.find('{').unwrap() + 1..body.find('}').unwrap()];
    let mut index = 0;
    for line in body.lines() {
        let code = line.split("//").next().unwrap();
        for item in code.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            assert!(!item.contains('='), "mimalloc.h gives {item} a value before {name}");
            if item == name {
                return index;
            }
            index += 1;
        }
    }
    panic!("{name} isn't in mimalloc.h");
}
