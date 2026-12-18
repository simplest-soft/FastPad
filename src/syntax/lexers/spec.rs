//! What the generic lexer knows about each C-like language (`Spec`), and its line states.

use super::keywords::*;
use crate::syntax::Lang;

#[derive(Default)]
pub(super) struct Spec {
    pub(super) keywords: &'static [&'static str],
    pub(super) types: &'static [&'static str],
    pub(super) constants: &'static [&'static str],
    pub(super) line_comments: &'static [&'static str],
    pub(super) block_comment: Option<(&'static str, &'static str)>,
    pub(super) nested_comments: bool,
    pub(super) case_insensitive: bool,
    pub(super) sq_strings: bool,
    pub(super) backtick_multiline: bool,
    pub(super) triple_quotes: bool,
    pub(super) triple_dq_only: bool,
    pub(super) rust_raw: bool,
    pub(super) cpp_raw: bool,
    pub(super) cs_verbatim: bool,
    pub(super) ps_here: bool,
    pub(super) ps_block_comment: bool,
    pub(super) preproc_hash: bool,
    pub(super) dollar_vars: bool,
    pub(super) multiline_dq: bool,
    pub(super) decorators: bool,
    pub(super) rust_lifetimes: bool,
    pub(super) macros_bang: bool,
    pub(super) dash_params: bool,
    pub(super) string_prefixes: &'static [&'static str],
    /// '' inside a single-quoted string is an escaped quote (SQL, PowerShell); no backslash escapes.
    pub(super) sq_doubled: bool,
}

pub(super) const ST_BLOCK: u8 = 1;
pub(super) const ST_TRIPLE_DQ: u8 = 2;
pub(super) const ST_TRIPLE_SQ: u8 = 3;
pub(super) const ST_BACKTICK: u8 = 4;
pub(super) const ST_VERBATIM: u8 = 5;
pub(super) const ST_DQ: u8 = 6;
pub(super) const ST_HERE_DQ: u8 = 7;
pub(super) const ST_HERE_SQ: u8 = 8;
pub(super) const ST_PS_COMMENT: u8 = 9;
pub(super) const ST_RUST_RAW: u8 = 0x10; // + hash count (0..15)
pub(super) const ST_CPP_RAW: u8 = 0x20; // + delimiter length (0..15)
pub(super) const ST_NESTED: u8 = 0x30; // + depth (1..15)

pub(super) fn spec_for(lang: Lang) -> Spec {
    let base = Spec { line_comments: &["//"], block_comment: Some(("/*", "*/")), ..Default::default() };
    match lang {
        Lang::C => Spec { keywords: C_KW, types: C_TY, constants: C_CONST, preproc_hash: true, string_prefixes: &["L", "u8", "u", "U"], ..base },
        Lang::Cpp => Spec { keywords: CPP_KW, types: CPP_TY, constants: C_CONST, preproc_hash: true, cpp_raw: true, string_prefixes: &["L", "u8", "u", "U"], ..base },
        Lang::CSharp => {
            Spec { keywords: CS_KW, types: CS_TY, constants: C_CONST, preproc_hash: true, cs_verbatim: true, decorators: false, triple_quotes: true, triple_dq_only: true, ..base }
        }
        Lang::Java => Spec { keywords: JAVA_KW, types: JAVA_TY, constants: C_CONST, decorators: true, triple_quotes: true, triple_dq_only: true, ..base },
        Lang::Kotlin => Spec { keywords: KT_KW, types: KT_TY, constants: C_CONST, decorators: true, triple_quotes: true, triple_dq_only: true, dollar_vars: true, ..base },
        Lang::Go => Spec { keywords: GO_KW, types: GO_TY, constants: &["true", "false", "nil", "iota"], backtick_multiline: true, ..base },
        Lang::Rust => Spec {
            keywords: RUST_KW,
            types: RUST_TY,
            constants: RUST_CONST,
            nested_comments: true,
            rust_raw: true,
            multiline_dq: true,
            rust_lifetimes: true,
            macros_bang: true,

            string_prefixes: &["b"],
            ..base
        },
        Lang::JavaScript => Spec { keywords: JS_KW, types: &[], constants: JS_CONST, sq_strings: true, backtick_multiline: true, decorators: true, ..base },
        Lang::TypeScript => Spec { keywords: TS_KW, types: TS_TY, constants: JS_CONST, sq_strings: true, backtick_multiline: true, decorators: true, ..base },
        Lang::Python => Spec {
            keywords: PY_KW,
            types: PY_TY,
            constants: PY_CONST,
            line_comments: &["#"],
            block_comment: None,
            sq_strings: true,
            triple_quotes: true,
            decorators: true,
            string_prefixes: &["r", "b", "f", "u", "rb", "br", "fr", "rf", "R", "B", "F", "U"],
            ..Default::default()
        },
        Lang::PowerShell => Spec {
            keywords: PS_KW,
            types: &[],
            constants: &["$true", "$false", "$null"],
            line_comments: &["#"],
            block_comment: None,
            case_insensitive: true,
            sq_strings: true,
            ps_here: true,
            ps_block_comment: true,
            sq_doubled: true,
            dollar_vars: true,
            multiline_dq: true,
            dash_params: true,
            ..Default::default()
        },
        Lang::Shell => Spec { keywords: SH_KW, line_comments: &["#"], sq_strings: true, dollar_vars: true, multiline_dq: true, backtick_multiline: false, ..Default::default() },
        // SQL: lex_line sends no other language here.
        _ => Spec {
            keywords: SQL_KW,
            types: SQL_TY,
            constants: &["true", "false"],
            line_comments: &["--"],
            block_comment: Some(("/*", "*/")),
            case_insensitive: true,
            sq_strings: true,
            sq_doubled: true,
            ..Default::default()
        },
    }
}

pub(super) fn in_list(list: &[&str], w: &str, ci: bool) -> bool {
    if ci { list.iter().any(|k| k.eq_ignore_ascii_case(w)) } else { list.contains(&w) }
}
