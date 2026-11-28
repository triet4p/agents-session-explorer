//! Source + decoder implementations for OMP JSONL and Codex JSONL/zstd.

pub mod codex;
pub mod omp;
pub mod source;
pub mod projection;
pub mod tool_projection;
pub mod util;

pub use codex::CodexDecoder;
pub use omp::OmpDecoder;
pub use source::{
    discover_all, discover_roots, path_identity, CodexSource, Discovery, DiscoveryRoots,
    OmpSource, RootReport,
};
pub use projection::extract_block;
pub use ase_core::{BlockProjection, ProjectionKind};
pub use tool_projection::{
    extract_tool_field, field_digest, limits as tool_limits, parse_mode, supported_fields,
    MODE_CONTENTS, MODE_METADATA, MODE_OFF,
    ToolCandidate, ToolField,
};
use ase_core::{err, Encoding, Result};
use std::fs;
pub use codex::decode_codex;
pub use omp::decode_omp;

/// Read raw bytes in *file* coordinates. zstd bytes are decompressed here so
/// that every downstream decoder sees a plain JSONL stream.
pub fn read_source_bytes(path: &str, encoding: Encoding) -> Result<Vec<u8>> {
    match encoding {
        Encoding::Jsonl => fs::read(path).map_err(|e| err(format!("read {path}: {e}"))),
        Encoding::JsonlZstd => {
            let file = fs::File::open(path).map_err(|e| err(format!("open {path}: {e}")))?;
            zstd::stream::decode_all(file).map_err(|e| err(format!("zstd decode {path}: {e}")))
        }
    }
}
