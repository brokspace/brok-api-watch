# Changelog

All notable changes to this project are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed

- CI pins brokspace/brok-shard-check to its first release, v0.2.0 (`bd8575d`), instead of a staging commit (brokspace/brok-shard-check#16).

## [0.1.3] - 2026-12-17

### Added

- Every release binary gets a GitHub artifact attestation (SLSA build provenance, signed keyless through Sigstore, `actions/attest-build-provenance` pinned by SHA). The Shard Hub verifies it for the signature and provenance of the version. Check it with `gh attestation verify <asset> -R brokspace/brok-api-watch` ([#33](https://github.com/brokspace/brok-api-watch/issues/33)).
- `Hub evidence` workflow (`.github/workflows/hub-evidence.yml`, run by hand on the release tag after the version is published): calls the trusted checker workflow of [brok-shard-check](https://github.com/brokspace/brok-shard-check), which checks the version and records the result on the Hub (Hub Policy Passed).

### Changed

- `shard.json` has a `purpose` that explains the file writes (the `perm.rationale` rule of brok-shard-check `public-registry`), so it now needs brok 0.22 or newer (`brok: ">=0.22.0, <1.0.0"`; brok 0.21 and older refuse a manifest with `purpose`).

## [0.1.2] - 2026-12-15

### Changed

- License: now MIT only (a single `LICENSE` file, `license = "MIT"` in the manifests); releases up to v0.1.1 remain available under MIT OR Apache-2.0 ([#15](https://github.com/brokspace/brok-api-watch/issues/15)).
- The pull request template asks for `Closes #<issue-number>` and for an approved issue (`ready-for-agent`, `ready-for-human`, `help wanted` or `good first issue`) within [SCOPE.md](https://github.com/brokspace/brok/blob/main/SCOPE.md); see [Pull requests start with an issue](https://github.com/brokspace/.github/blob/main/CONTRIBUTING.md#pull-requests-start-with-an-issue).
- CI: the `Issue first` check (`issue / check`, not required) and its report. A pull request from a fork without a linked, approved issue fails the check, gets the `needs-issue` label and one comment; bots, release automation and maintainers are not checked ([brokspace/.github#41](https://github.com/brokspace/.github/issues/41)).
- Code owners: `.github/CODEOWNERS` now lists the `@brokspace/maintainers` team next to `@paulowdev`, with explicit rules for the sensitive paths. Advisory only: no ruleset requires code owner review ([brokspace/brok-api-watch#19](https://github.com/brokspace/brok-api-watch/issues/19)).
- Dependencies: brok-sdk 0.5.0 and serde_json 1.0.156.

## [0.1.1] - 2026-12-09

### Security

- A path in a `file:changed` event was read through symbolic links, so a contract file that a checkout turned into a link to a file outside the member put that file's declarations into the report and the `api:affected` event on the next change. Contract files and the files of consumers are now read only when neither the file nor a folder on the way to it is a link and the path stays inside the member. A contract file that is a link is no longer compared (GHSA-9w6q-r88q-q446).
- The report was written to `<report>.md.tmp` through any link a repository committed there, which replaced the file the link names with the report text. The report now goes to a new file created exclusively in a folder that is not a link, and is renamed over the report; `.brokspace` and `.brokspace/reports` may not be links (GHSA-q7x7-mcm7-pxj9).

## [0.1.0] - 2026-12-02

### Added

- First version: warns when an OpenAPI, protobuf, GraphQL or route file of a Meta Workspace member changes in a way that may affect the members that consume it (`consumes_api`), citing the lines. Writes `.brokspace/reports/api-watch-<member>.md` and publishes `api:affected`. Needs brok 0.19, brok-agent 0.6 with `watch_members`, brok-sdk 0.4 ([brok#266](https://github.com/brokspace/brok/issues/266)).
- A measured false-positive rate on an example (`tests/measure.rs`).
