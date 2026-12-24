//! The engine behind Iterum. It has no window: the app and the command line both drive it.

pub mod backup;
pub mod db;
pub mod files;
pub mod guard;
pub mod machine;
pub mod quarantine;
pub mod win;

pub use iterum_format as format;
pub use iterum_format::{Code, Error, Result};
