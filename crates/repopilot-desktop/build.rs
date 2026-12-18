use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=repopilot.rc");
    println!("cargo:rerun-if-changed=../../assets/repopilot-icon.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = match std::env::var("CARGO_MANIFEST_DIR") {
        Ok(v) => PathBuf::from(v),
        Err(e) => panic!("CARGO_MANIFEST_DIR missing: {e}"),
    };
    let out_dir = match std::env::var("OUT_DIR") {
        Ok(v) => PathBuf::from(v),
        Err(e) => panic!("OUT_DIR missing: {e}"),
    };
    let rc_path = manifest_dir.join("repopilot.rc");
    let ico_path = manifest_dir.join("../../assets/repopilot-icon.ico");
    if !ico_path.is_file() {
        panic!("missing Windows icon asset at {}", ico_path.display());
    }

    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let artifact = if target_env == "gnu" {
        compile_with_windres(&manifest_dir, &rc_path, &out_dir)
    } else if target_env == "msvc" {
        compile_with_rc(&manifest_dir, &rc_path, &out_dir)
    } else {
        panic!("unsupported Windows target env for icon resource: {target_env}");
    };

    println!("cargo:rustc-link-arg-bins={}", artifact.display());
}

fn compile_with_windres(manifest_dir: &Path, rc_path: &Path, out_dir: &Path) -> PathBuf {
    let out_obj = out_dir.join("repopilot_icon.o");
    let status = Command::new("windres")
        .current_dir(manifest_dir)
        .arg("-i")
        .arg(rc_path)
        .arg("-o")
        .arg(&out_obj)
        .arg("-O")
        .arg("coff")
        .status();
    match status {
        Ok(s) if s.success() => out_obj,
        Ok(s) => panic!("windres failed with status {s}"),
        Err(e) => panic!("failed to run windres (ensure MinGW bin is in PATH): {e}"),
    }
}

fn compile_with_rc(manifest_dir: &Path, rc_path: &Path, out_dir: &Path) -> PathBuf {
    let out_res = out_dir.join("repopilot_icon.res");
    let rc_bin = find_rc_exe().unwrap_or_else(|| PathBuf::from("rc.exe"));
    let status = Command::new(&rc_bin)
        .current_dir(manifest_dir)
        .arg("/nologo")
        .arg(format!("/fo{}", out_res.display()))
        .arg(rc_path)
        .status();
    match status {
        Ok(s) if s.success() => out_res,
        Ok(s) => panic!("rc.exe ({}) failed with status {s}", rc_bin.display()),
        Err(e) => panic!("failed to run rc.exe ({}): {e}", rc_bin.display()),
    }
}

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let kits_root = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let entries = std::fs::read_dir(kits_root).ok()?;
    let mut versions: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path().join("x64").join("rc.exe"))
        .filter(|p| p.is_file())
        .collect();
    versions.sort();
    versions.pop()
}
