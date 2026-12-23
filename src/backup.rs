//! Copies finished recordings to a cloud storage with rclone, which knows the
//! services and keeps the credentials. Nothing is ever deleted there.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::Mutex;
use std::time::SystemTime;

use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::take;

/// Why the last upload failed, for the tray menu
static ERROR: Mutex<Option<String>> = Mutex::new(None);

pub fn error() -> Option<String> {
    ERROR.lock().ok()?.clone()
}

pub fn set_error(error: Option<String>) {
    if let Ok(mut current) = ERROR.lock() {
        *current = error;
    }
}

/// Name, size and time of each file; a change means there is something to upload.
pub type Files = BTreeMap<String, (u64, Option<SystemTime>)>;

/// The recordings in `folder`, without those that are still being written.
/// Files that are unchanged since `known` are not opened again.
pub fn finished_files(folder: &Path, known: Option<&Files>) -> io::Result<Files> {
    let mut files = Files::new();
    for entry in fs::read_dir(folder)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !take::is_recording(&name) {
            continue;
        }
        let listed = entry.metadata().ok().map(|m| (m.len(), m.modified().ok()));
        if let Some(state) = listed.filter(|state| known.and_then(|k| k.get(&name)) == Some(state)) {
            files.insert(name, state);
            continue;
        }
        // Not sharing it with writers fails while there is one
        let Ok(file) = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(entry.path()) else { continue };
        let Ok(meta) = file.metadata() else { continue };
        if meta.is_file() {
            files.insert(name, (meta.len(), meta.modified().ok()));
        }
    }
    Ok(files)
}

fn rclone(args: &[&str], input: &str) -> Result<Output, String> {
    let mut child = Command::new("rclone")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("rclone: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    child.wait_with_output().map_err(|e| format!("rclone: {e}"))
}

/// What a program complained about last.
pub(crate) fn last_line(output: &Output) -> String {
    let text = String::from_utf8_lossy(&output.stderr);
    text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("failed").trim().to_string()
}

/// Uploads `files` as far as `remote` does not have them yet.
pub fn upload(folder: &Path, remote: &str, files: &Files) -> Result<(), String> {
    let list: String = files.keys().map(|name| format!("{name}\n")).collect();
    let folder = folder.to_string_lossy();
    let output = rclone(&["copy", "--files-from-raw", "-", "--", &folder, remote], &list)?;
    if output.status.success() { Ok(()) } else { Err(format!("rclone: {}", last_line(&output))) }
}

/// Whether `remote` can be reached. The folder in it may not exist yet.
pub fn check(remote: &str) -> Result<(), String> {
    const DIRECTORY_NOT_FOUND: i32 = 3;
    // Without a colon rclone takes it for a folder on this computer
    if !remote.contains(':') {
        return Err(format!("{remote}: expected remote:bucket/folder"));
    }
    let output = rclone(&["lsf", "--max-depth", "1", "--retries", "1", "--", remote], "")?;
    match output.status.code() {
        Some(0 | DIRECTORY_NOT_FOUND) => Ok(()),
        _ => Err(format!("rclone: {}", last_line(&output))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store;

    #[test]
    fn a_file_counts_once_nobody_writes_it() {
        let dir = store::temp_dir("backup");
        fs::write(dir.join("done.flac"), "abc").unwrap();
        fs::write(dir.join("notes.txt"), "").unwrap();
        let writing = fs::File::create(dir.join("now.mp4")).unwrap();
        // A player does not get in the way
        let _reading = fs::File::open(dir.join("done.flac")).unwrap();
        let names = |files: Files| files.into_keys().collect::<Vec<_>>();
        let before = finished_files(&dir, None).unwrap();
        assert_eq!(names(before.clone()), ["done.flac"]);
        drop(writing);
        assert_eq!(names(finished_files(&dir, Some(&before)).unwrap()), ["done.flac", "now.mp4"]);
        let _ = fs::remove_dir_all(dir);
    }
}
