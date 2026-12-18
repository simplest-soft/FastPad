//! TOML 1.0 reader (tables, arrays of tables, dotted and quoted keys, inline tables, all
//! string kinds, hex/octal/binary and `_` separators; dates kept as strings) and writer.

mod read;
mod strings;
mod write;

pub use read::parse;
pub use write::write;

struct P<'a> {
    s: &'a str,
    b: &'a [u8],
    i: usize,
}
