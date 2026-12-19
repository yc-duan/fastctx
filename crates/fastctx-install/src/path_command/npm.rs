//! Resolve npm launchers without running Node or the package scripts.
//! Installed aliases before 1.x handed off to a separate fastctx package.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub(super) fn resolve(entry: &Path, canonical: &Path, text: &str) -> anyhow::Result<PathBuf> {
    let prefix = entry.parent().ok_or_else(|| anyhow::anyhow!("PATH wrapper has no directory"))?;
    for name in ["fastctx", "codex-fastctx"] {
        let slash = format!("node_modules/{name}/launcher.js");
        let backslash = slash.replace('/', "\\");
        let direct = canonical.file_name() == Some(OsStr::new("launcher.js"))
            && canonical.parent().is_some_and(|parent| parent.file_name() == Some(OsStr::new(name)));
        if !direct && !text.contains(&slash) && !text.contains(&backslash) {
            continue;
        }
        let package = if direct {
            canonical.parent().expect("launcher parent").to_path_buf()
        } else {
            prefix.join("node_modules").join(name)
        };
        let mut package = std::fs::canonicalize(package)?;
        let metadata = launcher(&package, name)?;
        let version = version(&metadata)?;
        if name == "codex-fastctx" && metadata["dependencies"]["fastctx"].is_string() {
            // Node resolves the platform package relative to the launcher
            // that imports it, which may have its own nested node_modules.
            let delegated = find(&package, Path::new("fastctx/launcher.js"))?;
            package = delegated.parent().expect("launcher parent").to_path_buf();
            let target = launcher(&package, "fastctx")?;
            anyhow::ensure!(
                target["version"] == metadata["dependencies"]["fastctx"],
                "codex-fastctx requires {}, but fastctx is {}",
                metadata["dependencies"]["fastctx"],
                target["version"]
            );
        }
        return native(&package, version);
    }
    anyhow::bail!("the PATH entry is an unrecognized wrapper; its actual kernel is unknown")
}

fn read(path: &Path) -> anyhow::Result<serde_json::Value> {
    Ok(serde_json::from_slice(&fastctx_platform::disk::read_bounded(path, 256 * 1024)?)?)
}

fn launcher(directory: &Path, name: &str) -> anyhow::Result<serde_json::Value> {
    let metadata = read(&directory.join("package.json"))?;
    anyhow::ensure!(
        metadata["name"] == name
            && metadata["bin"]["fastctx"] == "launcher.js"
            && directory.join("launcher.js").is_file(),
        "npm command does not name the {name} launcher"
    );
    Ok(metadata)
}

fn version(metadata: &serde_json::Value) -> anyhow::Result<&str> {
    metadata["version"].as_str().ok_or_else(|| anyhow::anyhow!("npm package has no version"))
}

fn find(package: &Path, relative: &Path) -> anyhow::Result<PathBuf> {
    for parent in package.ancestors().filter(|p| p.file_name() != Some(OsStr::new("node_modules"))) {
        let path = parent.join("node_modules").join(relative);
        if path.try_exists()? {
            return Ok(std::fs::canonicalize(path)?);
        }
    }
    anyhow::bail!("cannot find npm dependency {}; its actual kernel is unknown", relative.display())
}

fn native(package: &Path, expected: &str) -> anyhow::Result<PathBuf> {
    let os = if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        arch => arch,
    };
    let name = format!("@fastctx/{os}-{arch}");
    // The nearest package shadows higher ones, even if it is damaged.
    let manifest = find(package, &Path::new(&name).join("package.json"))?;
    let details = read(&manifest)?;
    let installed = version(&details)?;
    anyhow::ensure!(details["name"] == name, "unexpected npm package in {name}");
    anyhow::ensure!(installed == expected, "{name} is {installed}, this launcher requires {expected}");
    let binary = manifest.parent().expect("package directory").join("bin").join(crate::renewal::EXECUTABLE);
    anyhow::ensure!(super::executable(&binary), "npm package {name} has no executable at {}", binary.display());
    Ok(binary)
}
