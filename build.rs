//! Embeds the multi-resolution Windows `.ico` (`assets/icons/scry.ico`) into Windows
//! executable resource tables (`scry.exe`, `scry-chan.exe`, `scry-x.exe`). No-op on Linux/macOS.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[allow(dead_code)]
fn main() {
    embed_windows_icon("assets/icons/scry.ico");
}

pub fn embed_windows_icon(rel_ico_path: &str) {
    println!("cargo:rerun-if-changed={rel_ico_path}");
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let Ok(manifest_dir) = env::var("CARGO_MANIFEST_DIR") else {
        return;
    };
    let Ok(out_dir) = env::var("OUT_DIR") else {
        return;
    };

    let ico_path = Path::new(&manifest_dir).join(rel_ico_path);
    if !ico_path.is_file() {
        println!(
            "cargo:warning=Windows icon not found at {}; skipping .exe icon resource",
            ico_path.display()
        );
        return;
    }

    let out_dir_path = Path::new(&out_dir);
    let rc_path = out_dir_path.join("scry_icon.rc");
    let res_path = out_dir_path.join("scry_icon.res");

    // Escape backslashes for the Windows resource script string literal.
    let escaped_ico = ico_path.to_string_lossy().replace('\\', "\\\\");
    let rc_contents = format!("1 ICON \"{escaped_ico}\"\n");
    if let Err(err) = fs::write(&rc_path, rc_contents) {
        println!("cargo:warning=failed to write Windows .rc file: {err}");
        return;
    }

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();

    let compiled = if target_env == "gnu" {
        compile_with_windres(&rc_path, &res_path, &target_arch)
    } else {
        compile_with_rc(&rc_path, &res_path, &target_arch)
    };

    if compiled && res_path.is_file() {
        println!("cargo:rustc-link-arg-bins={}", res_path.display());
    } else {
        println!(
            "cargo:warning=could not compile Windows icon resource (rc.exe/llvm-rc/windres unavailable); continuing without embedded .exe icon"
        );
    }
}

fn compile_with_windres(rc_path: &Path, res_path: &Path, target_arch: &str) -> bool {
    let arch_windres = match target_arch {
        "x86_64" => Some("x86_64-w64-mingw32-windres"),
        "x86" => Some("i686-w64-mingw32-windres"),
        "aarch64" => Some("aarch64-w64-mingw32-windres"),
        _ => None,
    };
    let mut candidates: Vec<&str> = Vec::with_capacity(3);
    if let Some(prefixed) = arch_windres {
        candidates.push(prefixed);
    }
    candidates.push("llvm-windres");
    candidates.push("windres");

    for bin in candidates {
        if let Ok(status) = Command::new(bin)
            .arg(rc_path)
            .arg("-O")
            .arg("coff")
            .arg("-o")
            .arg(res_path)
            .status()
            && status.success()
        {
            return true;
        }
    }
    false
}

fn compile_with_rc(rc_path: &Path, res_path: &Path, target_arch: &str) -> bool {
    let mut candidates: Vec<PathBuf> = vec![
        PathBuf::from("rc.exe"),
        PathBuf::from("llvm-rc.exe"),
        PathBuf::from("llvm-rc"),
    ];
    let sdk_arch = match target_arch {
        "aarch64" => "arm64",
        "x86" => "x86",
        _ => "x64",
    };
    if let Ok(sdk_dir) = env::var("WindowsSdkDir") {
        collect_sdk_rc_bins(Path::new(&sdk_dir).join("bin"), sdk_arch, &mut candidates);
    }
    collect_sdk_rc_bins(
        PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin"),
        sdk_arch,
        &mut candidates,
    );

    for rc_bin in candidates {
        let mut cmd = Command::new(&rc_bin);
        cmd.arg("/nologo").arg("/fo").arg(res_path).arg(rc_path);
        if let Ok(status) = cmd.status()
            && status.success()
        {
            return true;
        }
    }
    false
}

fn collect_sdk_rc_bins(bin_root: PathBuf, sdk_arch: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(&bin_root) else {
        return;
    };
    let mut versions: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    // Prefer newest Windows SDK version first.
    versions.sort();
    versions.reverse();
    for ver in versions {
        let candidate = ver.join(sdk_arch).join("rc.exe");
        if candidate.is_file() {
            out.push(candidate);
        }
    }
}
