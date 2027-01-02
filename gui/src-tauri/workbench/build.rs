fn main() {
    for name in ["desktop", "mobile", "fastctx_editor"] {
        println!("cargo::rustc-check-cfg=cfg({name})");
    }
    println!("cargo::rustc-cfg=desktop");
    println!("cargo::rustc-cfg=fastctx_editor");
}
