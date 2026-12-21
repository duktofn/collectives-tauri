fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" && target_env == "msvc" {
        // Match Linux's 8 MiB default main-thread stack size so unoptimized debug
        // builds of GPUI layout + TextView + syntect/fancy-regex compilation do
        // not exhaust Windows MSVC's 1 MiB default stack.
        println!("cargo:rustc-link-arg-bins=/STACK:8388608");
    }
}
