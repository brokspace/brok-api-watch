//! A symbolic link in a member names a file somewhere else: its declarations are not read, and what was known of
//! the file is kept.

#![cfg(unix)]

use std::os::unix::fs::symlink;
use std::path::Path;

use brok_api_watch::watch::{self, Watch};

const OWN: &str = "openapi: 3.0.0\npaths:\n  /users:\n    get:\n      operationId: listUsers\n      responses:\n        \"200\": {description: ok}\n  /orders:\n    get:\n      responses:\n        \"200\": {description: ok}\n";
const THEIRS: &str = "openapi: 3.0.0\npaths:\n  /internal/payroll/salaries:\n    get:\n      operationId: listSalaries\n      responses:\n        \"200\": {description: ok}\n";

fn names(deltas: &[watch::Delta]) -> Vec<String> {
    deltas.iter().map(|d| d.symbol.name.clone()).collect()
}

struct Lab {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    outside: std::path::PathBuf,
}

fn lab() -> Lab {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("api");
    let outside = dir.path().join("outside");
    for folder in [&root, &root.join("docs"), &outside] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(root.join("openapi.yaml"), OWN).unwrap();
    std::fs::write(outside.join("private.yaml"), THEIRS).unwrap();
    Lab { root, outside, _dir: dir }
}

fn replace_with_link(path: &Path, target: &str) {
    std::fs::remove_file(path).unwrap();
    symlink(target, path).unwrap();
}

#[test]
fn a_contract_file_that_becomes_a_link_is_not_read() {
    let lab = lab();
    let mut watch = Watch::default();
    watch.prime("api", &lab.root);

    // A checkout turns the file into a link to the contract of another project.
    replace_with_link(&lab.root.join("openapi.yaml"), "../outside/private.yaml");
    let changed = ["openapi.yaml".to_owned()];
    assert!(watch.changes("api", &lab.root, &changed, &[]).is_empty(), "the link is not read");

    // And back to a file of its own, without `GET /orders`: compared with what the file said before the link, not with
    // what the link pointed to.
    std::fs::remove_file(lab.root.join("openapi.yaml")).unwrap();
    std::fs::write(lab.root.join("openapi.yaml"), OWN.replace("/orders", "/things")).unwrap();
    let found = names(&watch.changes("api", &lab.root, &changed, &[]));
    assert_eq!(found, ["GET /orders"], "{found:?}");
    assert!(!found.iter().any(|name| name.contains("payroll")));
}

#[test]
fn a_link_to_another_file_of_the_member_is_not_followed_either() {
    let lab = lab();
    std::fs::write(lab.root.join("docs/other.yaml"), THEIRS).unwrap();
    std::fs::write(lab.root.join("api.yaml"), OWN).unwrap();
    let mut watch = Watch::default();
    watch.prime("api", &lab.root);
    replace_with_link(&lab.root.join("api.yaml"), "docs/other.yaml");
    assert!(watch.changes("api", &lab.root, &["api.yaml".to_owned()], &[]).is_empty());
}

#[test]
fn a_folder_that_becomes_a_link_is_not_read() {
    let lab = lab();
    std::fs::write(lab.root.join("docs/openapi.yaml"), OWN).unwrap();
    let mut watch = Watch::default();
    watch.prime("api", &lab.root);

    std::fs::remove_dir_all(lab.root.join("docs")).unwrap();
    symlink("../outside", lab.root.join("docs")).unwrap();
    std::fs::write(lab.outside.join("openapi.yaml"), THEIRS).unwrap();
    assert!(watch.changes("api", &lab.root, &["docs/openapi.yaml".to_owned()], &[]).is_empty());
}

#[test]
fn paths_that_leave_the_member_are_not_read() {
    let lab = lab();
    std::fs::write(lab.outside.join("openapi.yaml"), THEIRS).unwrap();
    let mut watch = Watch::default();
    watch.prime("api", &lab.root);
    let outside = lab.outside.join("openapi.yaml").to_string_lossy().into_owned();
    // These have no baseline, so nothing is reported at first. A file that was read would become the baseline, and
    // the next call would report what it no longer declares.
    let changed = ["../outside/openapi.yaml".to_owned(), outside, "docs/../../outside/openapi.yaml".to_owned()];
    assert!(watch.changes("api", &lab.root, &changed, &[]).is_empty());
    std::fs::write(lab.outside.join("openapi.yaml"), OWN).unwrap();
    assert!(watch.changes("api", &lab.root, &changed, &[]).is_empty(), "no baseline was made from a path outside");
}

#[test]
fn a_consumer_file_behind_a_link_is_not_searched() {
    let lab = lab();
    let web = lab._dir.path().join("web");
    std::fs::create_dir_all(web.join("src")).unwrap();
    std::fs::write(lab.outside.join("secret.ts"), "fetch('/orders')\n").unwrap();
    symlink("../../outside/secret.ts", web.join("src/client.ts")).unwrap();
    let mut watch = Watch::default();
    watch.prime("api", &lab.root);
    std::fs::write(lab.root.join("openapi.yaml"), OWN.replace("/orders", "/things")).unwrap();
    let deltas = watch.changes("api", &lab.root, &["openapi.yaml".to_owned()], &[]);
    assert_eq!(names(&deltas), ["GET /orders"]);
    let findings = watch::analyze(&deltas, &[("web".to_owned(), web)], 3);
    assert_eq!(findings.iter().map(|f| f.total).sum::<usize>(), 0, "{findings:?}");
}
