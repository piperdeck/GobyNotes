//! Goby for Windows: Win32, with RichEdit for text (specs/apps/windows.md).
#![cfg(windows)]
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
pub mod form;
mod form_access;
pub mod home;
pub mod host;
pub mod list;
pub mod places;
pub mod pointer;
pub mod prefs;
pub mod samples;
pub mod settings;
pub mod stack;
pub mod stamps;
pub mod table;
pub mod theme;
pub mod view;
pub mod window;
