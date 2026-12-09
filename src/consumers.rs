//! Searching a consumer repository, read only, for the places that rely on a
//! declaration of an API.
//!
//! This is a text search, so what it finds are leads ("possibly affected"),
//! never proof: a string built at run time or a generated client under another
//! name is not found, and an unrelated route with the same path is.

use std::path::Path;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::api::{Kind, Search, Symbol, kind_of, path_hint, path_pattern, route_on_line};
use crate::fsutil::read_without_links;

/// Files larger than this are skipped.
const MAX_FILE_BYTES: u64 = 512 * 1024;
/// Files read in one search of one consumer.
const MAX_FILES: usize = 50_000;
/// Longest cited line.
const MAX_LINE_CHARS: usize = 160;
/// Extensions that are never source (documentation talks about an API, it does not call it).
const SKIPPED: [&str; 16] = [
    "lock", "map", "svg", "png", "jpg", "gif", "ico", "pdf", "zip", "woff", "woff2", "min.js", "md", "mdx", "rst",
    "txt",
];

/// A line of a consumer that mentions a declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Citation {
    pub member: String,
    /// Relative to the member, `/` separated.
    pub path: String,
    pub line: u32,
    pub text: String,
}

/// What was found for one declaration.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The first `max` places.
    pub citations: Vec<Citation>,
    /// All places found.
    pub total: usize,
    /// Why nothing was searched, when that is the case.
    pub skipped: Option<&'static str>,
}

struct Matcher {
    regex: Regex,
    hint: String,
    graphql_only: bool,
}

fn matchers(symbol: &Symbol) -> (Vec<Matcher>, Option<&'static str>) {
    let mut out = Vec::new();
    let mut skipped = None;
    for search in &symbol.searches {
        match search {
            Search::Path(path) => {
                if let Ok(regex) = Regex::new(&path_pattern(path)) {
                    out.push(Matcher { regex, hint: path_hint(path), graphql_only: false });
                }
            }
            Search::Words { words, graphql_only } => {
                let alternatives: Vec<String> = words.iter().map(|w| regex::escape(w)).collect();
                if let Ok(regex) = Regex::new(&format!(r"\b(?:{})\b", alternatives.join("|"))) {
                    let hint = words.iter().min_by_key(|w| w.len()).cloned().unwrap_or_default();
                    out.push(Matcher { regex, hint: hint.to_lowercase(), graphql_only: *graphql_only });
                }
            }
            Search::Skip(why) => skipped = Some(*why),
        }
    }
    let skipped = if out.is_empty() { skipped } else { None };
    (out, skipped)
}

/// Searches `root` (the consumer `member`) for every symbol, reading each file once.
/// The result has one entry per symbol, in order.
pub fn search(member: &str, root: &Path, symbols: &[Symbol], max: usize) -> Vec<Found> {
    let compiled: Vec<_> = symbols.iter().map(matchers).collect();
    let mut found: Vec<Found> =
        compiled.iter().map(|(_, skipped)| Found { skipped: *skipped, ..Found::default() }).collect();
    if compiled.iter().all(|(m, _)| m.is_empty()) {
        return found;
    }
    let walker = ignore::WalkBuilder::new(root).max_filesize(Some(MAX_FILE_BYTES)).build();
    for entry in walker.filter_map(Result::ok).filter(|e| e.file_type().is_some_and(|t| t.is_file())).take(MAX_FILES) {
        let Ok(in_member) = entry.path().strip_prefix(root) else { continue };
        let relative = in_member.to_string_lossy().replace('\\', "/");
        if SKIPPED.iter().any(|ext| relative.ends_with(&format!(".{ext}"))) {
            continue;
        }
        // A copy of the API's own definition is not a use of it.
        let kind = kind_of(&relative);
        if matches!(kind, Some(Kind::OpenApi | Kind::Proto)) {
            continue;
        }
        // The walk follows no link, but a file can be replaced by one after it was listed.
        let Some(bytes) = read_without_links(root, in_member, MAX_FILE_BYTES) else { continue };
        if bytes.iter().take(8_000).any(|b| *b == 0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        let lower = text.to_lowercase();
        let graphql_file = relative.ends_with(".graphql")
            || relative.ends_with(".gql")
            || lower.contains("gql")
            || lower.contains("graphql");
        for ((matchers, _), result) in compiled.iter().zip(&mut found) {
            for matcher in matchers {
                if (matcher.graphql_only && !graphql_file) || !lower.contains(&matcher.hint.to_lowercase()) {
                    continue;
                }
                for (index, line) in text.lines().enumerate() {
                    if !matcher.regex.is_match(line) {
                        continue;
                    }
                    // The consumer's own route is not a call.
                    if kind == Some(Kind::Routes) && route_on_line(line).is_some() {
                        continue;
                    }
                    let line_no = u32::try_from(index + 1).unwrap_or(u32::MAX);
                    if result.citations.iter().any(|c| c.path == relative && c.line == line_no) {
                        continue;
                    }
                    result.total += 1;
                    if result.citations.len() < max {
                        result.citations.push(Citation {
                            member: member.to_owned(),
                            path: relative.clone(),
                            line: line_no,
                            text: line.trim().chars().take(MAX_LINE_CHARS).collect(),
                        });
                    }
                }
            }
        }
    }
    found
}
