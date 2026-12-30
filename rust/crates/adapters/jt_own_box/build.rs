//! As WebAssembly the box may grow to 96 MB: a Worker has 128 MB for everything in it.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("wasi") {
        println!("cargo:rustc-link-arg-bins=--max-memory={}", 96 << 20);
    }
}
