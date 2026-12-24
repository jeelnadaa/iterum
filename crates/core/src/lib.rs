//! The engine behind Iterum. It has no window: the app and the command line both drive it.

pub mod admin;
pub mod apps;
pub mod backup;
pub mod db;
pub mod env;
pub mod exec;
pub mod extras;
pub mod files;
pub mod guard;
pub mod hands;
pub mod hardware;
pub mod install;
pub mod machine;
pub mod items;
pub mod packages;
pub mod places;
pub mod plan;
pub mod prefs;
pub mod projects;
pub mod quarantine;
pub mod recipes;
pub mod regs;
pub mod save;
pub mod scan;
pub mod storage;
pub mod tasks;
pub mod tools;
pub mod traces;
pub mod vault;
pub mod walk;
pub mod win;

pub use iterum_format as format;
pub use iterum_format::{Code, Error, Result};
