//! Shade Desk's daemon: the sites it knows, their databases and Valkey numbers, their processes and logs, and the
//! `.localhost` proxy in front of them (plans/d1-plan-2026-11-14.md).

pub mod env_file;
pub mod error;
pub mod home;
pub mod layout;
pub mod ports;
pub mod process;
pub mod registry;
pub mod secrets;

pub use error::{Error, Result};
