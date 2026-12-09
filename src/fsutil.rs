//! Reading the files of a member without following symbolic links.
//!
//! A repository can commit a symbolic link, or turn a folder into one, so that a
//! path of the member names a file somewhere else: a contract file of another
//! project, or any file of the user's. A walk of the member (`ignore`) follows
//! no link, but a path handed over by an event, or opened a moment after the
//! walk, did. Everything that reads a file of a member goes through here, and
//! what is not a regular file of the member itself is skipped like a missing one.

use std::fs::{File, Metadata};
use std::io::Read as _;
use std::path::{Component, Path};

/// `relative` as a path inside its folder: no `..`, no root, no drive. `None` for what a member cannot contain.
pub fn relative_path(relative: &str) -> Option<&Path> {
    let path = Path::new(relative);
    let plain = path.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    (plain && !path.is_absolute() && path.components().any(|c| matches!(c, Component::Normal(_)))).then_some(path)
}

/// What is at `relative` under `root`, or `None` when it or a folder on the way to it is a symbolic link (on
/// Windows, also a junction). `root` itself is not checked: a member reached through a link works.
pub fn metadata_without_links(root: &Path, relative: &Path) -> std::io::Result<Option<Metadata>> {
    let mut at = root.to_path_buf();
    let mut found = None;
    for component in relative.components() {
        let Component::Normal(part) = component else { continue };
        // Windows reads `a:b` as a stream of `a` and drops trailing dots and spaces: not names to follow.
        if cfg!(windows) && (part.to_string_lossy().contains(':') || part.to_string_lossy().ends_with(['.', ' '])) {
            return Ok(None);
        }
        at.push(part);
        let metadata = std::fs::symlink_metadata(&at)?;
        if metadata.file_type().is_symlink() {
            return Ok(None);
        }
        found = Some(metadata);
    }
    Ok(found)
}

/// Opens the regular file at `relative` under `root` for reading, following no link. What was opened is compared with
/// what is at the path afterwards, so a file that a checkout replaces by a link between the look and the open is not
/// read through it. `None` for a link, a folder or any other kind of file (a pipe would block).
pub fn open_without_links(root: &Path, relative: &Path) -> std::io::Result<Option<File>> {
    // Editors save by replacing the file: look again before giving up.
    for _ in 0..3 {
        let Some(before) = metadata_without_links(root, relative)? else { return Ok(None) };
        if !before.is_file() {
            return Ok(None);
        }
        let file = File::open(root.join(relative))?;
        match metadata_without_links(root, relative)? {
            Some(after) if same_file(&file.metadata()?, &after) => return Ok(Some(file)),
            Some(_) => {}
            None => return Ok(None),
        }
    }
    Ok(None)
}

/// The bytes of the regular file at `relative` under `root`, when it is not behind a link and has at most `max`
/// bytes. `None` for anything else, an unreadable file included: the callers skip what they cannot read.
pub fn read_without_links(root: &Path, relative: &Path, max: u64) -> Option<Vec<u8>> {
    let file = open_without_links(root, relative).ok()??;
    // One byte more than the limit: a file that grew since it was looked at is skipped as well.
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= max).then_some(bytes)
}

/// The text of the file at `relative` (a `/` separated path from an event or a walk), see [`read_without_links`].
pub fn read_text_without_links(root: &Path, relative: &str, max: u64) -> Option<String> {
    String::from_utf8(read_without_links(root, relative_path(relative)?, max)?).ok()
}

#[cfg(unix)]
fn same_file(a: &Metadata, b: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

/// The standard library has no file id for Windows yet; the time of creation tells another file apart.
#[cfg(windows)]
fn same_file(a: &Metadata, b: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt as _;
    b.is_file() && a.creation_time() == b.creation_time()
}

#[cfg(not(any(unix, windows)))]
fn same_file(_: &Metadata, b: &Metadata) -> bool {
    b.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_stay_inside() {
        for ok in ["a.yaml", "a/b.yaml", "./a/b.yaml"] {
            assert!(relative_path(ok).is_some(), "{ok}");
        }
        for bad in ["", ".", "../a.yaml", "a/../../b.yaml", "/etc/passwd"] {
            assert!(relative_path(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn reads_only_regular_files_inside() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("member");
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::write(root.join("a/file.yaml"), "mine").unwrap();
        std::fs::write(root.join("big.yaml"), "0123456789").unwrap();
        std::fs::write(dir.path().join("outside.yaml"), "theirs").unwrap();
        let read = |path: &str| read_text_without_links(&root, path, 8);
        assert_eq!(read("a/file.yaml").as_deref(), Some("mine"));
        assert_eq!(read("./a/file.yaml").as_deref(), Some("mine"));
        for path in ["big.yaml", "missing.yaml", "a", "../outside.yaml", "a/../../outside.yaml"] {
            assert_eq!(read(path), None, "{path}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink("../outside.yaml", root.join("out.yaml")).unwrap();
            symlink("a/file.yaml", root.join("in.yaml")).unwrap();
            symlink("..", root.join("up")).unwrap();
            symlink("a", root.join("alias")).unwrap();
            symlink("nowhere", root.join("broken.yaml")).unwrap();
            for path in ["out.yaml", "in.yaml", "up/outside.yaml", "alias/file.yaml", "broken.yaml"] {
                assert_eq!(read(path), None, "{path}");
            }
            // The member may itself be reached through a link, as `/var` is on macOS.
            symlink(&root, dir.path().join("member-link")).unwrap();
            let linked = dir.path().join("member-link");
            assert_eq!(read_text_without_links(&linked, "a/file.yaml", 8).as_deref(), Some("mine"));
            // A pipe would block a read: it is looked at before it is opened.
            let pipe = root.join("pipe.yaml");
            assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
            assert_eq!(read("pipe.yaml"), None);
        }
    }
}
