use std::{path::Path, process::Command};

fn main() {
    // ScreenCaptureKit's Rust bindings link a Swift bridge. Apple's compatibility
    // archives live next to the selected toolchain, outside the SDK search path.
    let output = Command::new("xcrun")
        .args(["--find", "swiftc"])
        .output()
        .expect("Install Xcode Command Line Tools");
    assert!(output.status.success(), "xcrun could not locate swiftc");
    let compiler = std::str::from_utf8(&output.stdout)
        .expect("invalid swiftc path")
        .trim();
    let usr = Path::new(compiler).parent().unwrap().parent().unwrap();
    println!(
        "cargo:rustc-link-search=native={}",
        usr.join("lib/swift/macosx").display()
    );
    println!("cargo:rerun-if-env-changed=DEVELOPER_DIR");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=mic-info.plist");
    let binary = env!("CARGO_PKG_NAME");
    let project = std::env::var("CARGO_MANIFEST_DIR").expect("Cargo project directory");
    println!(
        "cargo:rustc-link-arg-bin={binary}=-Wl,-sectcreate,__TEXT,__info_plist,{project}/mic-info.plist"
    );
}
