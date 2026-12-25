//! Goby for Windows: Win32, with RichEdit for text (specs/apps/windows.md).
#![cfg(windows)]
#[path = "../../../core/cxx/src/files.rs"]
pub mod files;
pub mod app;
mod access;
pub mod bar;
pub mod cells;
pub mod checklist;
pub mod clip;
pub mod draw;
mod elements;
pub mod field;
pub mod home;
pub mod host;
pub mod list;
pub mod places;
pub mod pointer;
pub mod samples;
pub mod stack;
pub mod table;
pub mod view;
pub mod window;
