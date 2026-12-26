fn main() {
    println!("cargo::rerun-if-changed=linker.ld");
    if std::env::var("TARGET").as_deref() == Ok("x86_64-unknown-none") {
        let root = env!("CARGO_MANIFEST_DIR");
        println!("cargo::rustc-link-arg-bin=krs-kernel=-T{root}/linker.ld");
        println!("cargo::rustc-link-arg-bin=krs-kernel=--no-pie");
    }
}
