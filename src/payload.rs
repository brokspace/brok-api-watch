//! The event this shard publishes.

use brok_sdk::Payload;
use serde::{Deserialize, Serialize};

use crate::api::Change;
use crate::consumers::Citation;

/// An API declaration of `provider` changed, and other repositories may rely on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiAffected {
    /// The member whose API changed.
    pub provider: String,
    /// What changed and where it is used.
    pub findings: Vec<ApiFinding>,
    /// The report file, relative to the workspace.
    pub report: String,
}

/// One changed declaration with the places that may be affected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiFinding {
    /// File of the provider, relative to it.
    pub file: String,
    /// `GET /users/{id}`, `UserService.GetUser`, ...
    pub symbol: String,
    pub change: Change,
    /// Possibly affected places (the first few).
    pub citations: Vec<Citation>,
    /// All places found.
    pub total: usize,
    /// Set when nothing could be searched, and why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_searched: Option<String>,
}

impl Payload for ApiAffected {
    const TOPIC: &'static str = "api:affected";
}
