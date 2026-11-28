use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Returns the path to the QPM binary.
pub fn qpm_bin() -> PathBuf {
    qpm_bin_with_default("qpm")
}

fn qpm_bin_with_default(default: &str) -> PathBuf {
    PathBuf::from(env::var_os("QPM_PATH").unwrap_or_else(|| default.into()))
}

/// Restores QPM packages and returns the directory used for the restore.
/// If `copy_to_out` is true, the manifest and its lockfile are copied to
/// `OUT_DIR/qpm`. A `qpm2.json` manifest selects QPM2. `QPM_PATH` can override
/// either executable.
pub fn restore(path: &Path, copy_to_out: bool) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let manifest_dir = if copy_to_out {
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").ok_or("CARGO_MANIFEST_DIR is missing")?)
    } else {
        path.to_path_buf()
    };
    let (manifest, lock, binary) = if manifest_dir.join("qpm2.json").is_file() {
        ("qpm2.json", "qpm2.shared.json", "qpm2")
    } else if manifest_dir.join("qpm.json").is_file() {
        ("qpm.json", "qpm.shared.json", "qpm")
    } else {
        return Err(format!("No QPM manifest found in {}", manifest_dir.display()).into());
    };

    let manifest_path = manifest_dir.join(manifest);
    let lock_path = manifest_dir.join(lock);
    println!("cargo:rerun-if-env-changed=QPM_PATH");
    println!("cargo:rerun-if-changed={}", manifest_path.display());
    if lock_path.is_file() {
        println!("cargo:rerun-if-changed={}", lock_path.display());
    }

    let restore_dir = if copy_to_out {
        let output = PathBuf::from(env::var_os("OUT_DIR").ok_or("OUT_DIR is missing")?).join("qpm");
        fs::create_dir_all(&output)?;
        fs::copy(&manifest_path, output.join(manifest))?;
        if lock_path.is_file() {
            fs::copy(&lock_path, output.join(lock))?;
        }
        output
    } else {
        manifest_dir
    };

    let status = Command::new(qpm_bin_with_default(binary))
        .current_dir(&restore_dir)
        .arg("restore")
        .status()?;
    if !status.success() {
        return Err(format!("{binary} restore failed with {status}").into());
    }
    Ok(restore_dir)
}
