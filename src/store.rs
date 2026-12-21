//! Typed, atomic per-export snapshots. Never serialize login requests.
use crate::page::Page;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

/// A private per-user workspace outside the Capture One plugin installation.
pub fn directory() -> Result<PathBuf> {
    let home = || env::var_os("HOME").map(PathBuf::from);
    let base = match env::consts::OS {
        "windows" => env::var_os("LOCALAPPDATA").map(PathBuf::from),
        "macos" => home().map(|h| h.join("Library/Application Support")),
        _ => home().map(|h| h.join(".local/share")),
    }
    .context("Cannot find the user's data directory.")?;
    let root = base.join("CaptureOneCommons");
    fs::create_dir_all(&root)?;
    Ok(root)
}

pub fn load<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// Replace the previous snapshot only after the new one is fully written.
pub fn save(path: &Path, data: &impl Serialize) -> Result<()> {
    let tmp = tempfile::NamedTempFile::new_in(path.parent().context("Missing data directory")?)?;
    serde_json::to_writer(tmp.as_file(), data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}

pub fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => Ok(result?),
    }
}

/// Save only editable metadata and the path to the original export.
#[derive(Serialize, Deserialize)]
pub struct Draft {
    pub path: PathBuf,
    pub page: Page,
}

/// A hash in the filename binds metadata to the original bytes across restarts.
pub fn pending(root: &Path) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "draft")
            && let Some(hash) = path.file_stem().and_then(|s| s.to_str())
            && let Some(draft) = load::<Draft>(&path)
        {
            files.push((draft.path, hash.to_owned()));
        }
    }
    files.sort();
    files
}

/// A stash belongs to a particular account and file. It cannot authorize publication.
#[derive(Serialize, Deserialize)]
pub struct Stash {
    pub account: String,
    pub key: String,
    pub offset: u64,
}
