use std::fs;
use std::path::Path;

fn main() {
    let version_path = Path::new("../../VERSION");
    println!("cargo:rerun-if-changed={}", version_path.display());
    let version = fs::read_to_string(version_path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "0.0.0".to_string());
    println!("cargo:rustc-env=XPTERA_VERSION={version}");
}
