# Changelog

All notable changes to this project are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-12-02

### Added

- First version: warns when an OpenAPI, protobuf, GraphQL or route file of a Meta Workspace member changes in a way that may affect the members that consume it (`consumes_api`), citing the lines. Writes `.brokspace/reports/api-watch-<member>.md` and publishes `api:affected`. Needs brok 0.19, brok-agent 0.6 with `watch_members`, brok-sdk 0.4 ([brok#266](https://github.com/brokspace/brok/issues/266)).
- A measured false-positive rate on an example (`tests/measure.rs`).
