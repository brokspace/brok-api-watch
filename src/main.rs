//! A Brokspace shard that warns when an API change in one Meta Workspace member
//! may affect the members that consume it.
//!
//! It reacts to `file:changed` events of a member (the agent's `watch_members`
//! setting), compares the member's OpenAPI, protobuf, GraphQL and route files
//! with how they were, and searches the members related to it with
//! `consumes_api` for the places that rely on what was removed or changed. It
//! writes a report under `.brokspace/reports/` and publishes `api:affected`.
//! It never writes in a member and uses no network.

use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Context;
use brok_api_watch::payload::ApiAffected;
use brok_api_watch::report;
use brok_api_watch::watch::{self, Watch};
use brok_sdk::prelude::*;
use tracing_subscriber::EnvFilter;

/// Must match `name` in shard.json.
const NAME: &str = env!("CARGO_PKG_NAME");
/// Places cited per declaration, unless `max_citations` says otherwise.
const DEFAULT_CITATIONS: usize = 3;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .with_target(false)
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .init();
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> anyhow::Result<()> {
    let (client, mut inbox) =
        BrokClient::connect_from_env(NAME, env!("CARGO_PKG_VERSION")).await.context("cannot join the brok bus")?;
    let context = client.context().clone();
    let root = context.workspace_root.clone();
    let max = context
        .settings
        .get("max_citations")
        .and_then(serde_json::Value::as_u64)
        .map_or(DEFAULT_CITATIONS, |n| usize::try_from(n).unwrap_or(DEFAULT_CITATIONS).clamp(1, 20));
    client.subscribe([TopicPattern::new(topics::FILE_CHANGED)?]).await?;

    let mut watch = Watch::default();
    for provider in watch::providers(&root) {
        if let Some(member) = context.members.iter().find(|m| m.id == provider) {
            let (id, dir) = (member.id.clone(), member.root.clone());
            watch = tokio::task::spawn_blocking(move || {
                watch.prime(&id, &dir);
                watch
            })
            .await?;
        }
    }
    tracing::info!(workspace = %root.display(), "{NAME} ready");

    loop {
        tokio::select! {
            event = inbox.recv() => match event {
                None => break,
                Some(event) if event.is::<Shutdown>() => break,
                Some(event) if event.is::<FileChanged>() => {
                    let change: FileChanged = event.decode()?;
                    let Some(member) = change.member.clone() else { continue };
                    let Some(info) = context.members.iter().find(|m| m.id == member) else { continue };
                    let (dir, workspace) = (info.root.clone(), root.clone());
                    let consumers: Vec<(String, PathBuf)> = watch::consumers_of(&root, &member)
                        .into_iter()
                        .filter_map(|id| context.members.iter().find(|m| m.id == id).map(|m| (id, m.root.clone())))
                        .collect();
                    if consumers.is_empty() {
                        continue;
                    }
                    // File reading and searching are blocking: keep them off the async runtime.
                    let (returned, outcome) = tokio::task::spawn_blocking(move || {
                        let mut watch = watch;
                        watch.prime(&member, &dir);
                        let deltas = watch.changes(&member, &dir, &change.changed, &change.deleted);
                        let outcome = (!deltas.is_empty()).then(|| {
                            let findings = watch::analyze(&deltas, &consumers, max);
                            let names: Vec<String> = consumers.iter().map(|(id, _)| id.clone()).collect();
                            let text = report::render(&member, &names, &findings);
                            let written = report::write(&workspace, &member, &text);
                            (member, findings, written)
                        });
                        (watch, outcome)
                    })
                    .await?;
                    watch = returned;
                    if let Some((provider, findings, written)) = outcome {
                        if let Err(e) = written {
                            tracing::warn!(error = %e, "cannot write the report");
                        }
                        let hits: usize = findings.iter().map(|f| f.total).sum();
                        tracing::info!(provider, declarations = findings.len(), places = hits, "API changed");
                        if hits > 0 {
                            let report = report::file_of(&provider);
                            client.emit(&ApiAffected { provider, findings, report }).await?;
                        }
                    }
                }
                Some(event) => tracing::debug!(topic = %event.topic, "ignoring event"),
            },
            _ = tokio::signal::ctrl_c() => break,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use brok_sdk::{Payload, ShardManifest, Topic};

    use super::*;

    #[test]
    fn manifest_matches_the_code() {
        let manifest = ShardManifest::from_json(include_str!("../shard.json")).unwrap();
        assert_eq!(manifest.name, NAME);
        assert_eq!(manifest.version.to_string(), env!("CARGO_PKG_VERSION"));
        let requirement = manifest.brok.as_ref().expect("shard.json declares the brok versions it supports");
        assert!(requirement.matches(&"0.19.0".parse().unwrap()), "{requirement} excludes the current brok");
        assert!(!manifest.permissions.network);

        let published = Topic::new(ApiAffected::TOPIC).unwrap();
        assert!(manifest.publishes_to.iter().any(|p| p.matches(&published)));
        let subscribed = Topic::new(FileChanged::TOPIC).unwrap();
        assert!(manifest.subscribes_to.iter().any(|p| p.matches(&subscribed)));
    }
}
