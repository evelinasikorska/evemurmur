fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rustc-link-arg-bin=eves-murmur=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bin=eves-murmur=/MANIFESTINPUT:{}/app.manifest",
        env!("CARGO_MANIFEST_DIR")
    );
}
