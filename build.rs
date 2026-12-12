use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is set by Cargo"));
        let out_obj = out_dir.join("app_icon.o");

        let status = Command::new("windres")
            .args(["assets/app.rc", "-I", "assets", "-O", "coff", "-o"])
            .arg(&out_obj)
            .status()
            .expect("failed to invoke windres to compile assets/app.rc");

        assert!(status.success(), "windres failed with status: {status}");
        println!("cargo:rustc-link-arg={}", out_obj.display());
    }
}
