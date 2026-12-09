//! The report written for people: what changed, and where it may matter.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use crate::payload::ApiFinding;

/// Folder of the reports, relative to the workspace.
pub const DIR: &str = ".brokspace/reports";

/// The report of `provider`, relative to the workspace.
pub fn file_of(provider: &str) -> String {
    format!("{DIR}/api-watch-{provider}.md")
}

/// Markdown for `findings` of `provider`, whose consumers are `consumers`.
pub fn render(provider: &str, consumers: &[String], findings: &[ApiFinding]) -> String {
    let mut out = format!("# Possible API impact: {provider}\n\n");
    out.push_str(&format!(
        "The API of `{provider}` changed. Its consumers ({}) **may be affected**. These are leads found by searching \
         their text, not proof: check each one.\n\n",
        consumers.iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join(", ")
    ));
    for finding in findings {
        out.push_str(&format!("## `{}` {} (in `{}`)\n\n", finding.symbol, finding.change.as_str(), finding.file));
        if let Some(why) = &finding.not_searched {
            out.push_str(&format!("Not searched: {why}.\n\n"));
        } else if finding.citations.is_empty() {
            out.push_str("No place found in the consumers.\n\n");
        }
        for c in &finding.citations {
            out.push_str(&format!("- `{}:{}:{}`: `{}`\n", c.member, c.path, c.line, c.text.replace('`', "'")));
        }
        if finding.total > finding.citations.len() {
            out.push_str(&format!("- and {} more\n", finding.total - finding.citations.len()));
        }
        out.push('\n');
    }
    out
}

/// Writes `text` as the report of `provider` in `workspace`, replacing the previous one.
///
/// A repository can commit anything under `.brokspace/`, symbolic links included, so the report goes through a
/// new file that is created exclusively (it fails on a name that exists, a link as well) in a folder that is not a
/// link, and is then renamed over the report. Nothing is written through a link, and a link at the name of the
/// report is replaced, not followed.
pub fn write(workspace: &Path, provider: &str, text: &str) -> std::io::Result<PathBuf> {
    if !is_plain_name(provider) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "the provider is not a plain name"));
    }
    let dir = reports_dir(workspace)?;
    let path = workspace.join(file_of(provider));
    let (temp, mut file) = create_new_file(&dir, provider)?;
    let written = file.write_all(text.as_bytes()).and_then(|()| file.sync_all());
    drop(file);
    match written.and_then(|()| std::fs::rename(&temp, &path)) {
        Ok(()) => Ok(path),
        Err(error) => {
            let _ = std::fs::remove_file(&temp);
            Err(error)
        }
    }
}

/// Member ids are lowercase letters, digits and dashes: anything that could name another folder is refused.
fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !name.starts_with('.')
}

/// The folder of the reports, made if it is missing. `.brokspace` and `reports` may not be links (on Windows,
/// junctions): a write would end up wherever they point. `workspace` itself may be reached through a link.
fn reports_dir(workspace: &Path) -> std::io::Result<PathBuf> {
    let mut at = workspace.to_path_buf();
    for part in DIR.split('/') {
        at.push(part);
        loop {
            match std::fs::symlink_metadata(&at) {
                Ok(metadata) if metadata.file_type().is_symlink() => {
                    return Err(std::io::Error::other(format!("{} is a symbolic link", at.display())));
                }
                Ok(metadata) if !metadata.is_dir() => {
                    return Err(std::io::Error::other(format!("{} is not a folder", at.display())));
                }
                Ok(_) => break,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => match std::fs::create_dir(&at) {
                    Ok(()) => break,
                    // Made by someone else since: look again.
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(e),
                },
                Err(e) => return Err(e),
            }
        }
    }
    Ok(at)
}

/// A new file in `dir` that did not exist: `create_new` fails on any existing name, a link (even a dangling one)
/// included. Another name is tried when one is taken.
fn create_new_file(dir: &Path, provider: &str) -> std::io::Result<(PathBuf, std::fs::File)> {
    let mut attempt = 0_u32;
    loop {
        let temp = dir.join(format!(".api-watch-{provider}.md.{}.{attempt}.tmp", std::process::id()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(file) => return Ok((temp, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && attempt < 16 => attempt += 1,
            Err(e) => return Err(e),
        }
    }
}
