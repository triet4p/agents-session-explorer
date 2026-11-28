//! Derived search layer: contentless SQLite FTS5 prose postings and CallSig
//! shingles pinned to one published address generation.
//!
//! This crate never imports a model, network or renderer. It reads metadata
//! from the pinned binary address and reopens evidence only through raw bytes.

pub mod publication;
pub mod reader;
pub mod tool_layer;
pub mod writer;

pub use publication::{open, Publication, ToolPublication, Unavailable};
pub use reader::{
    all_prose_blocks, block_by_selector, call_blocks_by_file, search, shingles_by_event,
    shingles_by_token, SearchHit,
};

pub use tool_layer::{
    is_tool_selector, publication as tool_publication, record_by_selector, search_tool,
    validate_meta, write_tool_layer, ToolCounts, ToolSearchHit, ToolWriterInput,
};
pub use writer::{write_postings, WriterInput, WriterStats};
