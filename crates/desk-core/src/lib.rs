//! Shade Desk's daemon: the sites it knows, their databases and Valkey numbers, their processes and logs, and the
//! `.localhost` proxy in front of them (plans/d1-plan-2026-11-14.md).

pub mod agent;
pub mod command;
pub mod console;
pub mod container;
pub mod daemon;
pub mod doctor;
pub mod e2e_lock;
pub mod env_editor;
pub mod env_file;
pub mod error;
pub mod files;
pub mod git;
pub mod home;
pub mod http;
pub mod image;
pub mod import;
pub mod layout;
pub mod logs;
pub mod module_dev;
pub mod new_site;
pub mod ports;
pub mod postgres;
pub mod process;
pub mod proxy;
pub mod queue;
pub mod registry;
pub mod secrets;
pub mod services;
pub mod site;
pub mod snapshot;
pub mod sse;
pub mod test_run;
pub mod valkey;

pub use error::{Error, Result};
