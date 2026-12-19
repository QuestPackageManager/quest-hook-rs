use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Returns the path to the QPM2 binary.
pub fn qpm_bin() -> PathBuf {
    PathBuf::from(env::var_os("QPM2_PATH").unwrap_or_else(|| "qpm2".into()))
}

/// Restores QPM2 packages from `path` and returns the directory used for the
/// restore. If `copy_to_out` is true, `qpm2.json` and its lockfile are copied
/// to `OUT_DIR/qpm`.
pub fn restore(path: &Path, copy_to_out: bool) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let manifest = "qpm2.json";
    let lock = "qpm2.shared.json";
    let manifest_path = path.join(manifest);
    if !manifest_path.is_file() {
        return Err(format!("{manifest} not found in {}", path.display()).into());
    }
    let lock_path = path.join(lock);
    println!("cargo:rerun-if-env-changed=QPM2_PATH");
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
        path.to_path_buf()
    };

    // A package's `ndk` field records the NDK the package itself builds with.
    // When a dependency's build script restores, the consuming project
    // supplies the NDK, and the dependency's pin must not reject it. Restoring
    // only downloads and stages packages, so the NDK is irrelevant here; the
    // actual compilation reads it separately, via cc and cargo-ndk.
    let status = Command::new(qpm_bin())
        .current_dir(&restore_dir)
        .env_remove("ANDROID_NDK_HOME")
        .arg("restore")
        .status()?;
    if !status.success() {
        return Err(format!("QPM2 restore failed with {status}").into());
    }
    Ok(restore_dir)
}
