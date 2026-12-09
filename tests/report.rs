//! The report is written without following a link under `.brokspace/`, which a repository can commit.

use std::path::Path;

use brok_api_watch::report;

const REPORT: &str = "# Possible API impact: api\n";

fn names(dir: &Path) -> Vec<String> {
    let mut found: Vec<String> =
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    found.sort();
    found
}

#[test]
fn a_report_replaces_the_previous_one_and_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let written = report::write(dir.path(), "api", "first\n").unwrap();
    assert_eq!(written, dir.path().join(report::file_of("api")));
    report::write(dir.path(), "api", REPORT).unwrap();
    assert_eq!(std::fs::read_to_string(&written).unwrap(), REPORT);
    assert_eq!(names(&dir.path().join(report::DIR)), ["api-watch-api.md"]);
}

#[test]
fn a_provider_that_names_another_place_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    for provider in ["", ".", "..", "a/b", "../x", "x/../../../y", "a\\b", ".hidden"] {
        assert!(report::write(dir.path(), provider, REPORT).is_err(), "{provider:?}");
    }
    assert!(!dir.path().join(".brokspace").exists());
}

#[cfg(unix)]
mod links {
    use std::os::unix::fs::symlink;

    use super::*;

    fn setup() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("workspace");
        std::fs::create_dir_all(workspace.join(report::DIR)).unwrap();
        let victim = dir.path().join("victim.txt");
        std::fs::write(&victim, "precious\n").unwrap();
        (dir, workspace, victim)
    }

    #[test]
    fn a_link_at_the_old_temporary_name_is_not_written_through() {
        let (_dir, workspace, victim) = setup();
        let reports = workspace.join(report::DIR);
        symlink(&victim, reports.join("api-watch-api.md.tmp")).unwrap();
        let written = report::write(&workspace, "api", REPORT).unwrap();
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "precious\n");
        assert_eq!(std::fs::read_to_string(&written).unwrap(), REPORT);
        assert!(!written.symlink_metadata().unwrap().file_type().is_symlink());
    }

    #[test]
    fn links_at_the_names_the_shard_uses_are_skipped_not_followed() {
        let (_dir, workspace, victim) = setup();
        let reports = workspace.join(report::DIR);
        let pid = std::process::id();
        for attempt in 0..4 {
            symlink(&victim, reports.join(format!(".api-watch-api.md.{pid}.{attempt}.tmp"))).unwrap();
        }
        // A link that points nowhere is a name taken too.
        symlink(workspace.join("missing"), reports.join(format!(".api-watch-api.md.{pid}.4.tmp"))).unwrap();
        let written = report::write(&workspace, "api", REPORT).unwrap();
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "precious\n");
        assert!(!workspace.join("missing").exists());
        assert_eq!(std::fs::read_to_string(written).unwrap(), REPORT);
    }

    #[test]
    fn a_link_at_the_name_of_the_report_is_replaced() {
        let (_dir, workspace, victim) = setup();
        let path = workspace.join(report::file_of("api"));
        symlink(&victim, &path).unwrap();
        report::write(&workspace, "api", REPORT).unwrap();
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "precious\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), REPORT);
        assert!(!path.symlink_metadata().unwrap().file_type().is_symlink());
    }

    #[test]
    fn a_reports_folder_that_is_a_link_is_refused() {
        let (dir, workspace, _victim) = setup();
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        std::fs::remove_dir(workspace.join(report::DIR)).unwrap();
        symlink(&elsewhere, workspace.join(report::DIR)).unwrap();
        assert!(report::write(&workspace, "api", REPORT).is_err());
        assert!(names(&elsewhere).is_empty());
    }

    #[test]
    fn a_brokspace_folder_that_is_a_link_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("workspace");
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(elsewhere.join("reports")).unwrap();
        symlink(&elsewhere, workspace.join(".brokspace")).unwrap();
        assert!(report::write(&workspace, "api", REPORT).is_err());
        assert!(names(&elsewhere.join("reports")).is_empty());
    }

    #[test]
    fn a_workspace_reached_through_a_link_works() {
        let (dir, workspace, _victim) = setup();
        symlink(&workspace, dir.path().join("workspace-link")).unwrap();
        let written = report::write(&dir.path().join("workspace-link"), "api", REPORT).unwrap();
        assert_eq!(std::fs::read_to_string(written).unwrap(), REPORT);
    }
}
