// Builds the launcher (64-bit; it also passes achievements to Steam) so it can be
// embedded in the patcher.
use std::path::PathBuf;
use std::process::Command;

fn build(krate: &str, target: &str, exe: &str, env_name: &str) {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let target_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join(format!("{krate}-target"));
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let status = Command::new(cargo)
        .args(["build", "--release", "--target", target, "--manifest-path"])
        .arg(manifest_dir.join(krate).join("Cargo.toml"))
        .arg("--target-dir")
        .arg(&target_dir)
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .status()
        .expect("failed to run cargo");
    assert!(status.success(), "building {krate} failed - see the errors above (it also needs: rustup target add {target})");
    println!("cargo:rustc-env={env_name}={}", target_dir.join(target).join("release").join(exe).display());
}

fn main() {
    build("launcher", "x86_64-pc-windows-msvc", "henry-launcher.exe", "HENRY_LAUNCHER_EXE");
    for p in ["launcher/src", "launcher/Cargo.toml", "launcher/build.rs", "src/common.rs", "src/win.rs", "src/inflate.rs"] {
        println!("cargo:rerun-if-changed={p}");
    }
}
