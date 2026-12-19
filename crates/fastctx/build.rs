//! The main thread builds the full nested CLI before dispatching, even
//! for --version. In a debug build the command and option builders alone
//! can outgrow the Windows default of 1 MiB. Reserve the same address
//! space as a node worker; only touched pages are committed.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let flag = match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
            Ok("msvc") => "/STACK:8388608",
            Ok("gnu") => "-Wl,--stack,8388608",
            _ => return,
        };
        println!("cargo:rustc-link-arg-bin=fastctx={flag}");
    }
}
