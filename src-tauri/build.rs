use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=native/Permissions.swift");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
        let archive = out.join("libsuperflow_permissions.a");
        let arch = env::var("CARGO_CFG_TARGET_ARCH").expect("target arch");
        let swift_arch = if arch == "aarch64" { "arm64" } else { "x86_64" };
        let target = format!("{swift_arch}-apple-macos13.0");
        // The notch renders at display rate; release builds get an optimized bridge.
        let optimize = if env::var("PROFILE").as_deref() == Ok("release") {
            "-O"
        } else {
            "-Onone"
        };
        let status = Command::new("xcrun")
            .args([
                "swiftc",
                optimize,
                "-target",
                &target,
                "-parse-as-library",
                "-emit-library",
                "-static",
                "-module-name",
                "SuperflowPermissions",
                "native/Permissions.swift",
                "-o",
            ])
            .arg(&archive)
            .status()
            .expect("Swift compiler");
        assert!(
            status.success(),
            "Swift permission bridge compilation failed"
        );
        let info = Command::new("xcrun")
            .args(["swiftc", "-target", &target, "-print-target-info"])
            .output()
            .expect("Swift target info");
        assert!(info.status.success(), "Swift target info failed");
        let value: serde_json::Value =
            serde_json::from_slice(&info.stdout).expect("Swift target info JSON");
        for path in value["paths"]["runtimeLibraryPaths"]
            .as_array()
            .expect("Swift runtime paths")
        {
            println!(
                "cargo:rustc-link-search=native={}",
                path.as_str().expect("runtime path")
            );
        }
        println!("cargo:rustc-link-search=native={}", out.display());
        println!("cargo:rustc-link-lib=static=superflow_permissions");
        for framework in [
            "AppKit",
            "AVFoundation",
            "ApplicationServices",
            "CoreGraphics",
            "IOKit",
            "Foundation",
            "Carbon",
        ] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
        println!("cargo:rustc-link-lib=dylib=swiftCore");
        println!("cargo:rustc-link-lib=dylib=swiftFoundation");
        println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    }
    tauri_build::build();
}
