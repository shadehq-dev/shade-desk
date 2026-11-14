//! Shade Desk's daemon: the sites it knows, their databases and Valkey numbers, their processes and logs, and the
//! `.localhost` proxy in front of them (plans/d1-plan-2026-11-14.md).

pub mod agent;
pub mod clients;
pub mod command;
pub mod container;
pub mod coolify;
pub mod daemon;
pub mod doctor;
pub mod e2e_lock;
pub mod env_file;
pub mod error;
pub mod home;
pub mod http;
pub mod layout;
pub mod logs;
pub mod new_site;
pub mod ports;
pub mod postgres;
pub mod process;
pub mod proxy;
pub mod pull;
pub mod registry;
pub mod secrets;
pub mod services;
pub mod share;
pub mod site;
pub mod snapshot;
pub mod sse;
pub mod test_run;
pub mod valkey;

pub use error::{Error, Result};
