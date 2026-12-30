//! Everything in Bagrut DB that is neither a window nor a PDF.
//!
//! A UI normally holds three things: a [`library::Library`] (catalog, tags and search), a
//! [`editor::SheetEditor`] (the open sheet) and a [`state::Store`] (what is saved on disk).

pub mod catalog;
pub mod changelog;
pub mod clock;
pub mod data;
pub mod download;
pub mod editor;
pub mod geom;
pub mod instructions;
pub mod labels;
pub mod library;
pub mod own;
pub mod pdfs;
pub mod search;
pub mod sheet;
pub mod similar;
pub mod state;
pub mod supplement;
pub mod table;
pub mod template;
pub mod text;
pub mod update;
pub mod validate;
pub mod watch;
pub mod web;

#[cfg(test)]
mod testutil;
