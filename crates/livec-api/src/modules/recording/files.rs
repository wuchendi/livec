//! Helpers for the volume of the recordings.

use std::{
    path::Path,
    time::{Duration, SystemTime},
};

use tokio::{fs, io, process::Command};

/// Gives the space that a user without privileges may still use on the volume of a directory.
pub(super) async fn free_bytes(directory: &Path) -> io::Result<u64> {
    let result = Command::new("df").args(["--output=avail", "-B1"]).arg(directory).output().await?;
    if !result.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&result.stderr).into_owned()));
    }
    // The first line is a heading
    let text = String::from_utf8_lossy(&result.stdout);
    text.lines().nth(1).and_then(|line| line.trim().parse().ok()).ok_or_else(|| io::Error::other("unexpected output of df"))
}

/// Lists names in a directory; a missing one is empty.
pub(super) async fn file_names(directory: &Path) -> io::Result<Vec<String>> {
    let mut entries = match fs::read_dir(directory).await {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut names = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        names.extend(entry.file_name().into_string());
    }
    Ok(names)
}

pub(super) async fn remove_directory(directory: &Path) -> io::Result<()> {
    unless_missing(fs::remove_dir_all(directory).await)
}

/// Accepts that the file is already gone.
pub(super) fn unless_missing(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

pub(super) async fn age(path: &Path) -> io::Result<Duration> {
    let modified = fs::metadata(path).await?.modified()?;
    Ok(SystemTime::now().duration_since(modified).unwrap_or_default())
}
