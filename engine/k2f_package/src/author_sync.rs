//! Workspace baseline between an author directory and a packed `.K2F`.
//! The package stays the durable State A. `source/` is a checkout.

use crate::error::PackageError;
use crate::package::Package;
use crate::paths::{self, is_font_path, is_schema_path};
use k2f_core::{canonical_json_string, sha256_hex};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const BASE_FILE: &str = "author-base.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncState {
    /// No `.K2F` on disk yet.
    NoPackage,
    /// Source and package match the baseline (or each other, if there is no baseline).
    InSync,
    /// Only the author directory differs from the baseline.
    SourceDirty,
    /// Only the packed `.K2F` differs from the baseline.
    PackageDirty,
    /// Both sides differ, or there is no baseline and the sides differ.
    Conflict,
}

#[derive(Debug, Serialize, Deserialize)]
struct AuthorBase {
    package: String,
    author_hash: String,
}

/// SHA-256 of the canonical author files. Lock, schemas, and signatures are
/// omitted. Font bytes are omitted (pack may subset CJK faces). Manifest
/// `engine_version` is blanked (compile rewrites it).
pub fn author_hash(package: &Package) -> Result<String, PackageError> {
    let files = package.to_file_map()?;
    let mut buf = Vec::new();
    for (path, bytes) in &files {
        if !is_author_path(path) {
            continue;
        }
        buf.extend_from_slice(path.as_bytes());
        buf.push(0);
        if is_font_path(path) {
            buf.extend_from_slice(&0u64.to_le_bytes());
            continue;
        }
        let payload;
        let bytes = if path == paths::MANIFEST {
            payload = blank_engine_version(bytes)?;
            payload.as_slice()
        } else {
            bytes.as_slice()
        };
        buf.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        buf.extend_from_slice(bytes);
    }
    Ok(sha256_hex(&buf))
}

pub fn decide_sync(
    source_hash: &str,
    package_hash: Option<&str>,
    baseline: Option<&str>,
) -> SyncState {
    let Some(package_hash) = package_hash else {
        return SyncState::NoPackage;
    };
    let Some(baseline) = baseline else {
        return if source_hash == package_hash {
            SyncState::InSync
        } else {
            SyncState::Conflict
        };
    };
    match (source_hash != baseline, package_hash != baseline) {
        (false, false) => SyncState::InSync,
        (true, false) => SyncState::SourceDirty,
        (false, true) => SyncState::PackageDirty,
        (true, true) => SyncState::Conflict,
    }
}

pub fn baseline_path(package: &Path) -> PathBuf {
    package
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("tmp")
        .join(BASE_FILE)
}

/// `None` when the file is missing, unreadable as JSON, or names another package.
pub fn read_baseline(package: &Path) -> Result<Option<String>, PackageError> {
    let path = baseline_path(package);
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)?;
    let base: AuthorBase = match serde_json::from_str(&text) {
        Ok(base) => base,
        Err(_) => return Ok(None),
    };
    let name = package.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if base.package != name {
        return Ok(None);
    }
    Ok(Some(base.author_hash))
}

pub fn write_baseline(package: &Path, author_hash: &str) -> Result<(), PackageError> {
    let path = baseline_path(package);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let name = package
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    let text = serde_json::to_string(&AuthorBase {
        package: name,
        author_hash: author_hash.to_string(),
    })
    .map_err(|e| PackageError::Other(e.to_string()))?;
    fs::write(path, text)?;
    Ok(())
}

/// Replace author files in `dest`. Leaves notes such as `content_and_design_*.md`.
pub fn overlay_author(package: &Package, dest: &Path) -> Result<(), PackageError> {
    fs::create_dir_all(dest)?;
    let files = author_files(package)?;
    for (rel, bytes) in &files {
        let path = dest.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, bytes)?;
    }
    for existing in list_author_files(dest)? {
        if !files.contains_key(&existing) {
            let path = dest.join(&existing);
            if path.is_file() {
                fs::remove_file(path)?;
            }
        }
    }
    Ok(())
}

fn author_files(package: &Package) -> Result<BTreeMap<String, Vec<u8>>, PackageError> {
    let mut files = package.to_file_map()?;
    files.retain(|path, _| is_author_path(path));
    Ok(files)
}

fn is_author_path(path: &str) -> bool {
    path != paths::LOCK && path != paths::SIGNATURES && !is_schema_path(path)
}

fn blank_engine_version(bytes: &[u8]) -> Result<Vec<u8>, PackageError> {
    let mut value: Value =
        serde_json::from_slice(bytes).map_err(|e| PackageError::Other(format!("manifest: {e}")))?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("engine_version".to_string(), Value::String(String::new()));
    }
    canonical_json_string(&value)
        .map(|s| s.into_bytes())
        .map_err(|e| PackageError::Other(e.to_string()))
}

fn list_author_files(dest: &Path) -> Result<Vec<String>, PackageError> {
    let mut out = Vec::new();
    for name in [paths::MANIFEST, paths::CHANGELOG] {
        if dest.join(name).is_file() {
            out.push(name.to_string());
        }
    }
    collect_files(dest, "content", &mut out)?;
    collect_files(dest, "styles", &mut out)?;
    collect_files(dest, "assets/fonts", &mut out)?;
    collect_files(dest, "assets/images", &mut out)?;
    collect_files(dest, "assets/data", &mut out)?;
    Ok(out)
}

fn collect_files(root: &Path, rel_dir: &str, out: &mut Vec<String>) -> Result<(), PackageError> {
    let dir = root.join(rel_dir);
    if !dir.exists() {
        return Ok(());
    }
    let mut stack = vec![dir];
    while let Some(current) = stack.pop() {
        for entry in fs::read_dir(&current)? {
            let path = entry?.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                let rel = path
                    .strip_prefix(root)
                    .map_err(|e| PackageError::Other(e.to_string()))?
                    .to_string_lossy()
                    .replace('\\', "/");
                if rel_dir == "content" && !rel.ends_with(".json") {
                    continue;
                }
                out.push(rel);
            }
        }
    }
    Ok(())
}
