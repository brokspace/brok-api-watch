//! What changed in a provider's API files, and who may be affected.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_yaml_ng::Value;

use crate::api::{self, Change, Symbol, kind_of, symbols};
use crate::consumers;
use crate::fsutil::read_text_without_links;
use crate::payload::ApiFinding;

/// API files read in one go, per member, when the shard starts.
const MAX_PRIME_FILES: usize = 5_000;
/// API files larger than this are skipped.
const MAX_API_BYTES: u64 = 2 * 1024 * 1024;
/// Declarations looked up for one change event.
const MAX_SYMBOLS: usize = 200;

/// The members that consume the API of `provider`, from the `workspace.relationships`
/// of `<workspace>/.brokspace/brok.yml` (read every time: `brok workspace relate` takes effect at once).
pub fn consumers_of(workspace: &Path, provider: &str) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(workspace.join(".brokspace").join("brok.yml")) else { return Vec::new() };
    let Ok(config) = serde_yaml_ng::from_str::<Value>(&text) else { return Vec::new() };
    let Some(list) = config.get("workspace").and_then(|w| w.get("relationships")).and_then(Value::as_sequence) else {
        return Vec::new();
    };
    let field = |item: &Value, key: &str| item.get(key).and_then(Value::as_str).map(str::to_owned);
    let mut out: Vec<String> = list
        .iter()
        .filter(|r| field(r, "kind").as_deref() == Some("consumes_api") && field(r, "to").as_deref() == Some(provider))
        .filter_map(|r| field(r, "from"))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Every provider of the workspace: the `to` of a `consumes_api` relationship.
pub fn providers(workspace: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(workspace.join(".brokspace").join("brok.yml")) else { return Vec::new() };
    let Ok(config) = serde_yaml_ng::from_str::<Value>(&text) else { return Vec::new() };
    let mut out: Vec<String> = config
        .get("workspace")
        .and_then(|w| w.get("relationships"))
        .and_then(Value::as_sequence)
        .into_iter()
        .flatten()
        .filter(|r| r.get("kind").and_then(Value::as_str) == Some("consumes_api"))
        .filter_map(|r| r.get("to").and_then(Value::as_str).map(str::to_owned))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// One declaration that is gone or different.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delta {
    pub file: String,
    pub change: Change,
    pub symbol: Symbol,
}

/// The declarations of every API file as last seen: what a change is compared with.
#[derive(Default)]
pub struct Watch {
    baseline: HashMap<(String, String), BTreeMap<String, Symbol>>,
    primed: HashSet<String>,
}

impl Watch {
    /// Reads the API files of `member` as they are now.
    pub fn prime(&mut self, member: &str, root: &Path) {
        if !self.primed.insert(member.to_owned()) {
            return;
        }
        let walker = ignore::WalkBuilder::new(root).max_filesize(Some(MAX_API_BYTES)).build();
        let files = walker.filter_map(Result::ok).filter(|e| e.file_type().is_some_and(|t| t.is_file()));
        for entry in files
            .filter_map(|e| {
                let relative = e.path().strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
                kind_of(&relative).map(|k| (relative, k))
            })
            .take(MAX_PRIME_FILES)
        {
            let (relative, kind) = entry;
            if let Some(text) = read_text_without_links(root, &relative, MAX_API_BYTES) {
                self.baseline.insert((member.to_owned(), relative), symbols(kind, &text));
            }
        }
    }

    /// Compares the API files among `changed` and `deleted` with what was seen before.
    pub fn changes(&mut self, member: &str, root: &Path, changed: &[String], deleted: &[String]) -> Vec<Delta> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for (path, is_deleted) in changed.iter().map(|p| (p, false)).chain(deleted.iter().map(|p| (p, true))) {
            let Some(kind) = kind_of(path) else { continue };
            if !seen.insert(path.clone()) {
                continue;
            }
            let key = (member.to_owned(), path.clone());
            let after = if is_deleted {
                BTreeMap::new()
            } else {
                // A link, a path that leaves the member and a file that cannot be read are skipped, and what was
                // known of the file is kept, like for a file that is half typed (see below).
                let Some(text) = read_text_without_links(root, path, MAX_API_BYTES) else { continue };
                symbols(kind, &text)
            };
            let before = self.baseline.get(&key);
            if !is_deleted && after.is_empty() && before.is_some_and(|b| !b.is_empty()) {
                // Half-typed, or no longer a contract file: keep what was known.
                continue;
            }
            if let Some(before) = before {
                out.extend(api::diff(before, &after).into_iter().map(|(change, symbol)| Delta {
                    file: path.clone(),
                    change,
                    symbol,
                }));
            }
            if after.is_empty() {
                self.baseline.remove(&key);
            } else {
                self.baseline.insert(key, after);
            }
        }
        out
    }
}

/// Looks for the places of `consumers` (id and directory) that rely on each change.
pub fn analyze(deltas: &[Delta], consumers: &[(String, PathBuf)], max: usize) -> Vec<ApiFinding> {
    let deltas = &deltas[..deltas.len().min(MAX_SYMBOLS)];
    let wanted: Vec<Symbol> = deltas.iter().map(|d| d.symbol.clone()).collect();
    let mut findings: Vec<ApiFinding> = deltas
        .iter()
        .map(|d| ApiFinding {
            file: d.file.clone(),
            symbol: d.symbol.name.clone(),
            change: d.change,
            citations: Vec::new(),
            total: 0,
            not_searched: None,
        })
        .collect();
    let mut searched = vec![false; findings.len()];
    for (id, root) in consumers {
        for (i, found) in consumers::search(id, root, &wanted, max).into_iter().enumerate() {
            if found.skipped.is_none() {
                searched[i] = true;
            } else {
                findings[i].not_searched = found.skipped.map(str::to_owned);
            }
            findings[i].total += found.total;
            let room = max.saturating_sub(findings[i].citations.len());
            findings[i].citations.extend(found.citations.into_iter().take(room));
        }
    }
    for (finding, searched) in findings.iter_mut().zip(searched) {
        if searched {
            finding.not_searched = None;
        }
    }
    findings
}
