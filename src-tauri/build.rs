use std::{env, fs, path::PathBuf};

/// Shipped shader file names (lower case) the runtime's `shader-replace/`
/// folder is expected to contain. The runtime ships the shader files; the
/// launcher keeps this manifest (generated from Tequila pre-0.3.0's
/// `shaders/replace/`) to audit foreign packs mixed into the folder.
fn emit_shipped_shaders() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let manifest = manifest_dir.join("shipped-shaders.txt");
    println!("cargo:rerun-if-changed={}", manifest.display());
    let text = fs::read_to_string(&manifest).unwrap_or_default();
    let mut names: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    names.sort_unstable();
    names.dedup();

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let mut code = String::from("pub(crate) const SHIPPED_SHADERS: &[&str] = &[\n");
    for name in &names {
        code.push_str(&format!("    {name:?},\n"));
    }
    code.push_str("];\n");
    fs::write(out_dir.join("shipped_shaders.rs"), code).unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    // Release identity embedded in the launcher binary.
    println!("cargo:rerun-if-env-changed=SUB_BOX_BUILD_ID");
    println!("cargo:rerun-if-env-changed=TEQUILA_BUILD_ID");
    println!("cargo:rerun-if-env-changed=SUB_BOX_UPDATE_REPO");
    let id = env::var("SUB_BOX_BUILD_ID")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| env::var("TEQUILA_BUILD_ID").ok().filter(|v| !v.is_empty()));
    println!("cargo:rustc-env=SUB_BOX_BUILD_ID={}", id.as_deref().unwrap_or("0.1.0-dev"));
    emit_shipped_shaders();
    tauri_build::build();
}
