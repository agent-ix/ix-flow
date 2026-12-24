//! Agent workflow runner: phase state machines with human gates, a
//! hash-chained event log and a local run store.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod cli;
pub mod definition;
pub mod envelope;
pub mod error;
pub mod event;
mod host;
pub mod instance;
pub mod invariants;
pub mod js;
pub mod json;
mod package;
pub mod provider;
pub mod runner;
mod schema;
mod shapes;
pub mod skill;
pub mod store;
pub mod template;
mod yaml;
