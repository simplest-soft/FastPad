//! YAML 1.2 (core schema) reader for the common subset (block and flow collections, all scalar
//! styles, block scalars, anchors and aliases, several documents), and a block-style writer.

mod flow;
mod lines;
mod read;
mod scalar;
mod write;

pub use read::parse;
pub use scalar::plain_scalar;
pub use write::{needs_quotes, write};
