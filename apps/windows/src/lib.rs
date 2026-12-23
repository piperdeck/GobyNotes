//! Goby's Windows editor on RichEdit, a trial (specs/long/2026-12-23-richedit-trial.md).
#![cfg(windows)]
#[path = "../../../core/cxx/src/files.rs"]
pub mod files;
mod access;
pub mod draw;
mod elements;
pub mod field;
pub mod home;
pub mod host;
pub mod samples;
pub mod table;
pub mod view;
pub mod window;
