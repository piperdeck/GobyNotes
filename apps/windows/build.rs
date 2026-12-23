//! Puts the icon and the name in Goby.exe, with the Windows SDK's `rc` (on the path in `scripts\build.cmd`).
fn main() {
    for f in ["goby.rc", "goby.ico"] { println!("cargo:rerun-if-changed={f}"); }
    let out = format!("{}\\goby.res", std::env::var("OUT_DIR").unwrap());
    assert!(std::process::Command::new("rc").args(["/nologo", "/fo", &out, "goby.rc"]).status().expect("rc.exe is on the path").success());
    println!("cargo:rustc-link-arg-bin=Goby={out}");
}
