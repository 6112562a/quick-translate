use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/quick-translate.ico");
    println!("cargo:rerun-if-changed=assets/app.rc");
    let res = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("quick-translate.res");
    let status = Command::new("rc.exe")
        .args(["/nologo", "/c65001", "/fo"])
        .arg(&res)
        .arg("assets/app.rc")
        .status()
        .expect(
            "Run cargo from the x64 Visual Studio developer shell with the Windows SDK on PATH",
        );
    assert!(status.success(), "Failed to build Windows icon resources");
    println!("cargo:rustc-link-arg={}", res.display());
}
