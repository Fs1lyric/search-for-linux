//! Linux-only code: where a Mac API has no direct equivalent (PLAN rule 2).

pub mod files;
pub mod keys;
pub mod web_extension;

pub use files::show_in_files;
