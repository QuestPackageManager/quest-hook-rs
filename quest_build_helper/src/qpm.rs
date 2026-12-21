use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Returns the path to the QPM2 binary.
pub fn qpm_bin() -> PathBuf {
    PathBuf::from(env::var_os("QPM2_PATH").unwrap_or_else(|| "qpm2".into()))
}

/// Options for [`restore_with`].
#[derive(Debug, Clone, Copy)]
pub struct RestoreOptions {
    /// Copy `qpm2.json` and its lockfile to `OUT_DIR/qpm` and restore there,
    /// instead of restoring in place.
    pub copy_to_out: bool,

    /// A dependency crate's build script runs inside the consuming project,
    /// which supplies the NDK through `ANDROID_NDK_HOME`. When this is true
    /// (the default), the package's own `ndk` pin is dropped from the copies
    /// of the manifests that are restored, so QPM2 uses the project's NDK as
    /// given instead of resolving one of its own or rejecting the project's.
    /// When false, the pin is validated and a mismatch fails the build, which
    /// is what a package building native code in its own checkout wants.
    /// Only has an effect together with [`Self::copy_to_out`].
    pub skip_ndk_resolve: bool,
}

impl Default for RestoreOptions {
    fn default() -> Self {
        Self {
            copy_to_out: false,
            skip_ndk_resolve: true,
        }
    }
}

/// Restores QPM2 packages from `path` and returns the directory used for the
/// restore, with the default options: see [`restore_with`].
pub fn restore(path: &Path, copy_to_out: bool) -> Result<PathBuf, Box<dyn std::error::Error>> {
    restore_with(
        path,
        RestoreOptions {
            copy_to_out,
            ..RestoreOptions::default()
        },
    )
}

/// Restores QPM2 packages from `path` and returns the directory used for the
/// restore. If `copy_to_out` is true, `qpm2.json` and its lockfile are copied
/// to `OUT_DIR/qpm`.
pub fn restore_with(
    path: &Path,
    options: RestoreOptions,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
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

    let restore_dir = if options.copy_to_out {
        let output = PathBuf::from(env::var_os("OUT_DIR").ok_or("OUT_DIR is missing")?).join("qpm");
        fs::create_dir_all(&output)?;
        fs::copy(&manifest_path, output.join(manifest))?;
        if lock_path.is_file() {
            fs::copy(&lock_path, output.join(lock))?;
        }
        if options.skip_ndk_resolve {
            // The consuming project supplies the NDK through
            // ANDROID_NDK_HOME; the restored copy must not carry a pin of its
            // own, so QPM2 takes that NDK as given.
            drop_ndk(&output.join(manifest))?;
            drop_ndk(&output.join(lock))?;
        }
        output
    } else {
        path.to_path_buf()
    };

    let status = Command::new(qpm_bin())
        .current_dir(&restore_dir)
        .arg("restore")
        .status()?;
    if !status.success() {
        return Err(format!("QPM2 restore failed with {status}").into());
    }
    Ok(restore_dir)
}

/// Removes `workspace.ndk` from a copy of a package manifest, leaving the
/// original files untouched.
fn drop_ndk(path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    if !path.is_file() {
        return Ok(());
    }
    let mut value: serde_json::Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let had_ndk = value
        .get("workspace")
        .and_then(|workspace| workspace.get("ndk"))
        .is_some();
    if had_ndk {
        if let Some(workspace) = value
            .get_mut("workspace")
            .and_then(serde_json::Value::as_object_mut)
        {
            workspace.remove("ndk");
        }
        fs::write(path, format!("{}\n", serde_json::to_string_pretty(&value)?))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_ndk_removes_only_the_pin() {
        let dir = env::temp_dir().join(format!("quest-build-helper-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("qpm2.json");
        fs::write(
            &file,
            r#"{"id": "x", "workspace": {"ndk": "^27.2.12479018", "build": ["cargo ndk build"]}}"#,
        )
        .unwrap();

        drop_ndk(&file).unwrap();

        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        let workspace = value["workspace"].as_object().unwrap();
        assert!(!workspace.contains_key("ndk"));
        assert_eq!(workspace["build"], serde_json::json!(["cargo ndk build"]));
        assert_eq!(value["id"], "x");
        fs::remove_dir_all(&dir).unwrap();
    }
}
