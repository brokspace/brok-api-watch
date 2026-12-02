//! The report written for people: what changed, and where it may matter.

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
pub fn write(workspace: &Path, provider: &str, text: &str) -> std::io::Result<PathBuf> {
    let path = workspace.join(file_of(provider));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("md.tmp");
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, &path)?;
    Ok(path)
}
