//! Everything in Bagrut DB that is neither a window nor a PDF.
//!
//! A UI normally holds three things: a [`library::Library`] (catalog, tags and search), a
//! [`editor::SheetEditor`] (the open sheet) and a [`state::Store`] (what is saved on disk).

pub mod catalog;
pub mod data;
pub mod download;
pub mod editor;
pub mod geom;
pub mod labels;
pub mod library;
pub mod pdfs;
pub mod search;
pub mod sheet;
pub mod state;
pub mod table;
pub mod text;
pub mod validate;

#[cfg(test)]
mod testutil;
