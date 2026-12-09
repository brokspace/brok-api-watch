//! Warns when an API change in one repository may affect the ones that consume it.

pub mod api;
pub mod consumers;
pub mod fsutil;
pub mod payload;
pub mod report;
pub mod watch;
