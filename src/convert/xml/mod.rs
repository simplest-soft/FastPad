//! XML reader (elements, attributes as `@name`, mixed text as `#text`, repeated elements as
//! lists, CDATA and entities) and writer.

mod entities;
mod read;
mod write;

pub use entities::{decode_entities, escape};
pub use read::parse;
pub use write::write;
