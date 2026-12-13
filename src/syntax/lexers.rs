//! Hand-written line lexers.

use super::{Lang, Span, Tok};

/// Colours `line` (without its line ending) starting in `state`; returns the state for the
/// next line. Spans are byte ranges on char boundaries, sorted and non-overlapping.
pub fn lex_line(lang: Lang, line: &str, state: u8, out: &mut Vec<Span>) -> u8 {
    let mut lx = Lx { b: line.as_bytes(), out, i: 0 };
    match lang {
        Lang::Plain => state,
        Lang::Json => lex_json(&mut lx),
        Lang::Xml => lex_markup(&mut lx, state, false),
        Lang::Html => lex_markup(&mut lx, state, true),
        Lang::Css => lex_css(&mut lx, state),
        Lang::Yaml => lex_yaml(&mut lx, state),
        Lang::Toml => lex_toml(&mut lx, state),
        Lang::Ini => lex_ini(&mut lx),
        Lang::Markdown => lex_markdown(&mut lx, state),
        Lang::Csv => lex_csv(&mut lx, state, b','),
        Lang::Tsv => lex_csv(&mut lx, state, b'\t'),
        Lang::Batch => lex_batch(&mut lx),
        _ => lex_generic(&mut lx, spec_for(lang), state),
    }
}

struct Lx<'a, 'b> {
    b: &'a [u8],
    out: &'b mut Vec<Span>,
    i: usize,
}

impl Lx<'_, '_> {
    fn push(&mut self, start: usize, end: usize, tok: Tok) {
        if end <= start || tok == Tok::Normal {
            return;
        }
        if let Some(l) = self.out.last_mut()
            && l.tok == tok
            && l.end as usize == start
        {
            l.end = end as u32;
            return;
        }
        self.out.push(Span { start: start as u32, end: end as u32, tok });
    }
    fn at(&self, s: &str) -> bool {
        self.b[self.i..].starts_with(s.as_bytes())
    }
    fn peek(&self, k: usize) -> u8 {
        *self.b.get(self.i + k).unwrap_or(&0)
    }
    fn len(&self) -> usize {
        self.b.len()
    }
    /// Finds `pat` from `from`; returns the index after it.
    fn find_from(&self, from: usize, pat: &[u8]) -> Option<usize> {
        self.b.get(from..)?.windows(pat.len()).position(|w| w == pat).map(|p| from + p + pat.len())
    }
    fn rest(&mut self, tok: Tok) {
        let (s, e) = (self.i, self.len());
        self.push(s, e, tok);
        self.i = e;
    }
    fn ident_end(&self, from: usize) -> usize {
        let mut j = from;
        while j < self.b.len() && is_ident(self.b[j]) {
            j += 1;
        }
        j
    }
    fn number_end(&self, from: usize) -> usize {
        let b = self.b;
        let mut j = from;
        if j + 1 < b.len() && b[j] == b'0' && matches!(b[j + 1], b'x' | b'X' | b'b' | b'B' | b'o' | b'O') {
            j += 2;
        }
        while j < b.len() {
            let c = b[j];
            let part = c.is_ascii_alphanumeric() || c == b'_' || (c == b'.' && j + 1 < b.len() && b[j + 1].is_ascii_digit());
            // An exponent sign (not in hex numbers).
            let sign = (c == b'+' || c == b'-') && j > from && matches!(b[j - 1], b'e' | b'E') && !b[from..j].iter().any(|c| matches!(c, b'x' | b'X'));
            if part || sign {
                j += 1;
            } else {
                break;
            }
        }
        j
    }
    /// Scans a quoted string starting after the opening quote; returns (end, closed).
    fn string_end(&self, from: usize, quote: u8, escapes: bool, doubled: bool) -> (usize, bool) {
        let b = self.b;
        let mut j = from;
        while j < b.len() {
            let c = b[j];
            if escapes && c == b'\\' {
                j += 2;
                continue;
            }
            if c == quote {
                if doubled && j + 1 < b.len() && b[j + 1] == quote {
                    j += 2;
                    continue;
                }
                return (j + 1, true);
            }
            j += 1;
        }
        (b.len(), false)
    }
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80
}

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c >= 0x80
}

fn is_punct(c: u8) -> bool {
    matches!(c, b'+' | b'-' | b'*' | b'/' | b'%' | b'=' | b'<' | b'>' | b'!' | b'&' | b'|' | b'^' | b'~' | b'?' | b':')
}

// ---------------------------------------------------------------- generic C-like lexer

#[derive(Default)]
struct Spec {
    keywords: &'static [&'static str],
    types: &'static [&'static str],
    constants: &'static [&'static str],
    line_comments: &'static [&'static str],
    block_comment: Option<(&'static str, &'static str)>,
    nested_comments: bool,
    case_insensitive: bool,
    sq_strings: bool,
    backtick_multiline: bool,
    triple_quotes: bool,
    triple_dq_only: bool,
    rust_raw: bool,
    cpp_raw: bool,
    cs_verbatim: bool,
    ps_here: bool,
    ps_block_comment: bool,
    preproc_hash: bool,
    dollar_vars: bool,
    multiline_dq: bool,
    decorators: bool,
    rust_lifetimes: bool,
    macros_bang: bool,
    dash_params: bool,
    string_prefixes: &'static [&'static str],
    /// '' inside a single-quoted string is an escaped quote (SQL, PowerShell); no backslash escapes.
    sq_doubled: bool,
}

const ST_BLOCK: u8 = 1;
const ST_TRIPLE_DQ: u8 = 2;
const ST_TRIPLE_SQ: u8 = 3;
const ST_BACKTICK: u8 = 4;
const ST_VERBATIM: u8 = 5;
const ST_DQ: u8 = 6;
const ST_HERE_DQ: u8 = 7;
const ST_HERE_SQ: u8 = 8;
const ST_PS_COMMENT: u8 = 9;
const ST_RUST_RAW: u8 = 0x10; // + hash count (0..15)
const ST_CPP_RAW: u8 = 0x20; // + delimiter length (0..15)
const ST_NESTED: u8 = 0x30; // + depth (1..15)

fn spec_for(lang: Lang) -> Spec {
    const C_KW: &[&str] = &[
        "auto",
        "break",
        "case",
        "const",
        "continue",
        "default",
        "do",
        "else",
        "enum",
        "extern",
        "for",
        "goto",
        "if",
        "inline",
        "register",
        "restrict",
        "return",
        "sizeof",
        "static",
        "struct",
        "switch",
        "typedef",
        "union",
        "volatile",
        "while",
        "_Bool",
        "_Static_assert",
    ];
    const C_TY: &[&str] = &[
        "char",
        "double",
        "float",
        "int",
        "long",
        "short",
        "signed",
        "unsigned",
        "void",
        "size_t",
        "int8_t",
        "int16_t",
        "int32_t",
        "int64_t",
        "uint8_t",
        "uint16_t",
        "uint32_t",
        "uint64_t",
        "bool",
        "wchar_t",
        "FILE",
        "ptrdiff_t",
        "intptr_t",
        "uintptr_t",
    ];
    const CPP_KW: &[&str] = &[
        "alignas",
        "alignof",
        "and",
        "asm",
        "break",
        "case",
        "catch",
        "class",
        "co_await",
        "co_return",
        "co_yield",
        "concept",
        "const",
        "consteval",
        "constexpr",
        "constinit",
        "const_cast",
        "continue",
        "decltype",
        "default",
        "delete",
        "do",
        "dynamic_cast",
        "else",
        "enum",
        "explicit",
        "export",
        "extern",
        "final",
        "for",
        "friend",
        "goto",
        "if",
        "inline",
        "mutable",
        "namespace",
        "new",
        "noexcept",
        "not",
        "operator",
        "or",
        "override",
        "private",
        "protected",
        "public",
        "reinterpret_cast",
        "requires",
        "return",
        "sizeof",
        "static",
        "static_assert",
        "static_cast",
        "struct",
        "switch",
        "template",
        "this",
        "thread_local",
        "throw",
        "try",
        "typedef",
        "typeid",
        "typename",
        "union",
        "using",
        "virtual",
        "volatile",
        "while",
    ];
    const CPP_TY: &[&str] = &[
        "auto",
        "bool",
        "char",
        "char8_t",
        "char16_t",
        "char32_t",
        "double",
        "float",
        "int",
        "long",
        "short",
        "signed",
        "unsigned",
        "void",
        "wchar_t",
        "size_t",
        "string",
        "vector",
        "map",
        "set",
        "unique_ptr",
        "shared_ptr",
        "std",
        "int32_t",
        "int64_t",
        "uint8_t",
        "uint32_t",
        "uint64_t",
    ];
    const CS_KW: &[&str] = &[
        "abstract",
        "as",
        "async",
        "await",
        "base",
        "break",
        "case",
        "catch",
        "checked",
        "class",
        "const",
        "continue",
        "default",
        "delegate",
        "do",
        "else",
        "enum",
        "event",
        "explicit",
        "extern",
        "finally",
        "fixed",
        "for",
        "foreach",
        "get",
        "goto",
        "if",
        "implicit",
        "in",
        "init",
        "interface",
        "internal",
        "is",
        "lock",
        "namespace",
        "new",
        "operator",
        "out",
        "override",
        "params",
        "partial",
        "private",
        "protected",
        "public",
        "readonly",
        "record",
        "ref",
        "required",
        "return",
        "sealed",
        "set",
        "sizeof",
        "stackalloc",
        "static",
        "struct",
        "switch",
        "this",
        "throw",
        "try",
        "typeof",
        "unchecked",
        "unsafe",
        "using",
        "var",
        "virtual",
        "volatile",
        "when",
        "where",
        "while",
        "yield",
        "with",
        "value",
    ];
    const CS_TY: &[&str] = &[
        "bool",
        "byte",
        "char",
        "decimal",
        "double",
        "dynamic",
        "float",
        "int",
        "long",
        "nint",
        "nuint",
        "object",
        "sbyte",
        "short",
        "string",
        "uint",
        "ulong",
        "ushort",
        "void",
        "String",
        "Int32",
        "Int64",
        "List",
        "Dictionary",
        "Task",
        "IEnumerable",
        "Span",
    ];
    const JAVA_KW: &[&str] = &[
        "abstract",
        "assert",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "default",
        "do",
        "else",
        "enum",
        "extends",
        "final",
        "finally",
        "for",
        "goto",
        "if",
        "implements",
        "import",
        "instanceof",
        "interface",
        "native",
        "new",
        "package",
        "permits",
        "private",
        "protected",
        "public",
        "record",
        "return",
        "sealed",
        "static",
        "strictfp",
        "super",
        "switch",
        "synchronized",
        "this",
        "throw",
        "throws",
        "transient",
        "try",
        "var",
        "volatile",
        "while",
        "yield",
    ];
    const JAVA_TY: &[&str] = &["boolean", "byte", "char", "double", "float", "int", "long", "short", "void", "String", "Object", "Integer", "Long", "List", "Map", "Set"];
    const KT_KW: &[&str] = &[
        "abstract",
        "annotation",
        "as",
        "break",
        "by",
        "catch",
        "class",
        "companion",
        "const",
        "constructor",
        "continue",
        "crossinline",
        "data",
        "do",
        "else",
        "enum",
        "external",
        "final",
        "finally",
        "for",
        "fun",
        "get",
        "if",
        "import",
        "in",
        "infix",
        "init",
        "inline",
        "inner",
        "interface",
        "internal",
        "is",
        "lateinit",
        "noinline",
        "object",
        "open",
        "operator",
        "out",
        "override",
        "package",
        "private",
        "protected",
        "public",
        "reified",
        "return",
        "sealed",
        "set",
        "super",
        "suspend",
        "tailrec",
        "this",
        "throw",
        "try",
        "typealias",
        "val",
        "var",
        "vararg",
        "when",
        "where",
        "while",
    ];
    const KT_TY: &[&str] = &["Any", "Boolean", "Byte", "Char", "Double", "Float", "Int", "Long", "Nothing", "Short", "String", "Unit", "List", "Map", "Set", "Array"];
    const GO_KW: &[&str] = &[
        "break",
        "case",
        "chan",
        "const",
        "continue",
        "default",
        "defer",
        "else",
        "fallthrough",
        "for",
        "func",
        "go",
        "goto",
        "if",
        "import",
        "interface",
        "map",
        "package",
        "range",
        "return",
        "select",
        "struct",
        "switch",
        "type",
        "var",
    ];
    const GO_TY: &[&str] = &[
        "bool",
        "byte",
        "complex64",
        "complex128",
        "error",
        "float32",
        "float64",
        "int",
        "int8",
        "int16",
        "int32",
        "int64",
        "rune",
        "string",
        "uint",
        "uint8",
        "uint16",
        "uint32",
        "uint64",
        "uintptr",
        "any",
    ];
    const RUST_KW: &[&str] = &[
        "as",
        "async",
        "await",
        "break",
        "const",
        "continue",
        "crate",
        "dyn",
        "else",
        "enum",
        "extern",
        "fn",
        "for",
        "if",
        "impl",
        "in",
        "let",
        "loop",
        "match",
        "mod",
        "move",
        "mut",
        "pub",
        "ref",
        "return",
        "self",
        "Self",
        "static",
        "struct",
        "super",
        "trait",
        "type",
        "unsafe",
        "use",
        "where",
        "while",
        "yield",
        "macro_rules",
        "union",
    ];
    const RUST_TY: &[&str] = &[
        "bool", "char", "f32", "f64", "i8", "i16", "i32", "i64", "i128", "isize", "str", "u8", "u16", "u32", "u64", "u128", "usize", "String", "Vec", "Option", "Result", "Box",
        "Rc", "Arc", "HashMap", "HashSet", "BTreeMap",
    ];
    const RUST_CONST: &[&str] = &["true", "false", "None", "Some", "Ok", "Err"];
    const JS_KW: &[&str] = &[
        "async",
        "await",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "debugger",
        "default",
        "delete",
        "do",
        "else",
        "export",
        "extends",
        "finally",
        "for",
        "from",
        "function",
        "get",
        "if",
        "import",
        "in",
        "instanceof",
        "let",
        "new",
        "of",
        "return",
        "set",
        "static",
        "super",
        "switch",
        "this",
        "throw",
        "try",
        "typeof",
        "var",
        "void",
        "while",
        "with",
        "yield",
    ];
    const TS_KW: &[&str] = &[
        "abstract",
        "as",
        "async",
        "await",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "declare",
        "default",
        "delete",
        "do",
        "else",
        "enum",
        "export",
        "extends",
        "finally",
        "for",
        "from",
        "function",
        "get",
        "if",
        "implements",
        "import",
        "in",
        "infer",
        "instanceof",
        "interface",
        "is",
        "keyof",
        "let",
        "module",
        "namespace",
        "new",
        "of",
        "private",
        "protected",
        "public",
        "readonly",
        "return",
        "satisfies",
        "set",
        "static",
        "super",
        "switch",
        "this",
        "throw",
        "try",
        "type",
        "typeof",
        "var",
        "void",
        "while",
        "yield",
    ];
    const TS_TY: &[&str] = &["any", "bigint", "boolean", "never", "number", "object", "string", "symbol", "unknown", "void", "Array", "Promise", "Record"];
    const JS_CONST: &[&str] = &["true", "false", "null", "undefined", "NaN", "Infinity"];
    const PY_KW: &[&str] = &[
        "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in",
        "is", "lambda", "match", "case", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with", "yield", "self",
    ];
    const PY_TY: &[&str] = &["int", "float", "str", "bytes", "bool", "list", "dict", "set", "tuple", "object", "type", "complex", "frozenset"];
    const PY_CONST: &[&str] = &["True", "False", "None"];
    const PS_KW: &[&str] = &[
        "begin",
        "break",
        "catch",
        "class",
        "continue",
        "data",
        "do",
        "dynamicparam",
        "else",
        "elseif",
        "end",
        "enum",
        "exit",
        "filter",
        "finally",
        "for",
        "foreach",
        "function",
        "if",
        "in",
        "param",
        "process",
        "return",
        "switch",
        "throw",
        "trap",
        "try",
        "until",
        "using",
        "while",
        "workflow",
        "-eq",
        "-ne",
        "-gt",
        "-lt",
        "-ge",
        "-le",
        "-and",
        "-or",
        "-not",
        "-like",
        "-match",
    ];
    const SH_KW: &[&str] = &[
        "if",
        "then",
        "else",
        "elif",
        "fi",
        "case",
        "esac",
        "for",
        "while",
        "until",
        "do",
        "done",
        "in",
        "function",
        "select",
        "time",
        "return",
        "exit",
        "local",
        "export",
        "readonly",
        "declare",
        "source",
        "echo",
        "cd",
        "set",
        "unset",
        "shift",
        "eval",
        "exec",
        "trap",
        "RUN",
        "FROM",
        "COPY",
        "CMD",
        "ENTRYPOINT",
        "ENV",
        "WORKDIR",
        "ARG",
        "EXPOSE",
        "VOLUME",
        "USER",
        "LABEL",
        "ADD",
    ];
    const SQL_KW: &[&str] = &[
        "add",
        "all",
        "alter",
        "and",
        "any",
        "as",
        "asc",
        "begin",
        "between",
        "by",
        "case",
        "check",
        "column",
        "commit",
        "constraint",
        "create",
        "cross",
        "database",
        "default",
        "delete",
        "desc",
        "distinct",
        "drop",
        "else",
        "end",
        "exec",
        "exists",
        "foreign",
        "from",
        "full",
        "group",
        "having",
        "if",
        "in",
        "index",
        "inner",
        "insert",
        "into",
        "is",
        "join",
        "key",
        "left",
        "like",
        "limit",
        "not",
        "null",
        "offset",
        "on",
        "or",
        "order",
        "outer",
        "primary",
        "procedure",
        "references",
        "replace",
        "return",
        "right",
        "rollback",
        "select",
        "set",
        "table",
        "then",
        "top",
        "transaction",
        "trigger",
        "truncate",
        "union",
        "unique",
        "update",
        "values",
        "view",
        "when",
        "where",
        "with",
        "over",
        "partition",
    ];
    const SQL_TY: &[&str] = &[
        "bigint",
        "bit",
        "blob",
        "boolean",
        "char",
        "date",
        "datetime",
        "decimal",
        "double",
        "float",
        "int",
        "integer",
        "nchar",
        "numeric",
        "nvarchar",
        "real",
        "smallint",
        "text",
        "time",
        "timestamp",
        "tinyint",
        "varchar",
        "uuid",
        "json",
    ];
    const C_CONST: &[&str] = &["true", "false", "NULL", "nullptr", "null"];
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

fn in_list(list: &[&str], w: &str, ci: bool) -> bool {
    if ci { list.iter().any(|k| k.eq_ignore_ascii_case(w)) } else { list.contains(&w) }
}

/// Continues a multi-line construct; returns the new state (0 when it ended on this line).
fn continue_state(lx: &mut Lx, sp: &Spec, state: u8) -> u8 {
    let start = lx.i;
    let close = |lx: &mut Lx, pat: &[u8], tok: Tok| -> bool {
        match lx.find_from(lx.i, pat) {
            Some(e) => {
                lx.push(start, e, tok);
                lx.i = e;
                true
            }
            None => {
                lx.rest(tok);
                false
            }
        }
    };
    match state {
        ST_BLOCK => {
            let end = sp.block_comment.map(|b| b.1).unwrap_or("*/");
            if close(lx, end.as_bytes(), Tok::Comment) { 0 } else { ST_BLOCK }
        }
        ST_PS_COMMENT => {
            if close(lx, b"#>", Tok::Comment) {
                0
            } else {
                ST_PS_COMMENT
            }
        }
        ST_TRIPLE_DQ => {
            if close(lx, b"\"\"\"", Tok::String) {
                0
            } else {
                ST_TRIPLE_DQ
            }
        }
        ST_TRIPLE_SQ => {
            if close(lx, b"'''", Tok::String) {
                0
            } else {
                ST_TRIPLE_SQ
            }
        }
        ST_BACKTICK => {
            let (e, closed) = lx.string_end(lx.i, b'`', sp.sq_strings, false);
            lx.push(start, e, Tok::String);
            lx.i = e;
            if closed { 0 } else { ST_BACKTICK }
        }
        ST_VERBATIM => {
            let (e, closed) = lx.string_end(lx.i, b'"', false, true);
            lx.push(start, e, Tok::String);
            lx.i = e;
            if closed { 0 } else { ST_VERBATIM }
        }
        ST_DQ => {
            let (e, closed) = lx.string_end(lx.i, b'"', !sp.ps_here, sp.ps_here);
            lx.push(start, e, Tok::String);
            lx.i = e;
            if closed { 0 } else { ST_DQ }
        }
        ST_HERE_DQ | ST_HERE_SQ => {
            let end = if state == ST_HERE_DQ { "\"@" } else { "'@" };
            if lx.b.starts_with(end.as_bytes()) {
                lx.push(0, 2, Tok::String);
                lx.i = 2;
                0
            } else {
                lx.rest(Tok::String);
                state
            }
        }
        s if (ST_RUST_RAW..ST_RUST_RAW + 16).contains(&s) => {
            let hashes = (s - ST_RUST_RAW) as usize;
            let mut pat = vec![b'"'];
            pat.extend(std::iter::repeat_n(b'#', hashes));
            if close(lx, &pat, Tok::String) { 0 } else { s }
        }
        s if (ST_CPP_RAW..ST_CPP_RAW + 16).contains(&s) => {
            let dl = (s - ST_CPP_RAW) as usize;
            let b = lx.b;
            let mut j = lx.i;
            while j < b.len() {
                if b[j] == b')' && j + dl + 1 < b.len() + 1 && b.get(j + dl + 1) == Some(&b'"') {
                    lx.push(start, j + dl + 2, Tok::String);
                    lx.i = j + dl + 2;
                    return 0;
                }
                j += 1;
            }
            lx.rest(Tok::String);
            s
        }
        s if (ST_NESTED + 1..ST_NESTED + 16).contains(&s) => {
            let mut depth = (s - ST_NESTED) as i32;
            let b = lx.b;
            let mut j = lx.i;
            while j < b.len() {
                if b[j..].starts_with(b"/*") {
                    depth += 1;
                    j += 2;
                } else if b[j..].starts_with(b"*/") {
                    depth -= 1;
                    j += 2;
                    if depth == 0 {
                        lx.push(start, j, Tok::Comment);
                        lx.i = j;
                        return 0;
                    }
                } else {
                    j += 1;
                }
            }
            lx.rest(Tok::Comment);
            ST_NESTED + depth.min(15) as u8
        }
        _ => 0,
    }
}

fn lex_generic(lx: &mut Lx, sp: Spec, mut state: u8) -> u8 {
    if state != 0 {
        state = continue_state(lx, &sp, state);
        if state != 0 {
            return state;
        }
    }
    let b = lx.b;
    while lx.i < b.len() {
        let c = b[lx.i];
        let s = lx.i;
        if c == b' ' || c == b'\t' {
            lx.i += 1;
            continue;
        }
        if sp.line_comments.iter().any(|p| lx.at(p)) {
            lx.rest(Tok::Comment);
            break;
        }
        if sp.ps_block_comment && lx.at("<#") {
            lx.i += 2;
            let st = continue_state(lx, &sp, ST_PS_COMMENT);
            fix_start(lx, s);
            if st != 0 {
                return st;
            }
            continue;
        }
        if let Some((open, _)) = sp.block_comment
            && lx.at(open)
        {
            lx.i += open.len();
            let st = if sp.nested_comments { continue_state(lx, &sp, ST_NESTED + 1) } else { continue_state(lx, &sp, ST_BLOCK) };
            fix_start(lx, s);
            if st != 0 {
                return st;
            }
            continue;
        }
        if sp.preproc_hash && c == b'#' && b[..s].iter().all(|c| *c == b' ' || *c == b'\t') {
            // Directive name plus the rest of the line (strings inside are fine as preproc).
            let mut e = s + 1;
            while e < b.len() && (b[e] == b' ') {
                e += 1;
            }
            let e = lx.ident_end(e);
            lx.push(s, e, Tok::Preproc);
            lx.i = e;
            continue;
        }
        if sp.ps_here && c == b'@' && (lx.peek(1) == b'"' || lx.peek(1) == b'\'') && b[s + 2..].iter().all(|c| *c == b' ' || *c == b'\t') {
            let st = if lx.peek(1) == b'"' { ST_HERE_DQ } else { ST_HERE_SQ };
            lx.rest(Tok::String);
            return st;
        }
        if sp.cs_verbatim && (lx.at("@\"") || lx.at("$@\"") || lx.at("@$\"")) {
            lx.i += if c == b'@' && lx.peek(1) == b'"' { 2 } else { 3 };
            let st = continue_state(lx, &sp, ST_VERBATIM);
            fix_start(lx, s);
            if st != 0 {
                return st;
            }
            continue;
        }
        if sp.rust_raw && (c == b'r' || (c == b'b' && lx.peek(1) == b'r')) {
            let mut j = s + if c == b'b' { 2 } else { 1 };
            let mut hashes = 0;
            while j < b.len() && b[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            if j < b.len() && b[j] == b'"' && (hashes > 0 || j == s + 1 || j == s + 2) && (s == 0 || !is_ident(b[s - 1])) {
                lx.i = j + 1;
                let st = continue_state(lx, &sp, ST_RUST_RAW + hashes.min(15) as u8);
                fix_start(lx, s);
                if st != 0 {
                    return st;
                }
                continue;
            }
        }
        if sp.cpp_raw && (c == b'R' || ((c == b'L' || c == b'u' || c == b'U') && lx.peek(1) == b'R')) {
            let r = if c == b'R' { s } else { s + 1 };
            if b.get(r + 1) == Some(&b'"')
                && let Some(p) = b[r + 2..].iter().position(|&c| c == b'(')
                && p <= 16
            {
                lx.i = r + 3 + p;
                let st = continue_state(lx, &sp, ST_CPP_RAW + p.min(15) as u8);
                fix_start(lx, s);
                if st != 0 {
                    return st;
                }
                continue;
            }
        }
        if sp.triple_quotes && (lx.at("\"\"\"") || (!sp.triple_dq_only && lx.at("'''"))) {
            let st0 = if c == b'"' { ST_TRIPLE_DQ } else { ST_TRIPLE_SQ };
            lx.i += 3;
            let st = continue_state(lx, &sp, st0);
            fix_start(lx, s);
            if st != 0 {
                return st;
            }
            continue;
        }
        if c == b'"' {
            if sp.multiline_dq {
                lx.i += 1;
                let st = continue_state(lx, &sp, ST_DQ);
                fix_start(lx, s);
                if st != 0 {
                    return st;
                }
            } else {
                let (e, _) = lx.string_end(s + 1, b'"', true, false);
                lx.push(s, e, Tok::String);
                lx.i = e;
            }
            continue;
        }
        if c == b'\'' {
            if sp.rust_lifetimes {
                // 'a' or '\n' is a char; 'a (no closing quote) is a lifetime.
                let close = if lx.peek(1) == b'\\' {
                    b[s + 2..].iter().position(|&c| c == b'\'').map(|p| s + 3 + p)
                } else {
                    let ch_len = std::str::from_utf8(&b[s + 1..]).ok().and_then(|t| t.chars().next()).map(|c| c.len_utf8()).unwrap_or(1);
                    if b.get(s + 1 + ch_len) == Some(&b'\'') { Some(s + 2 + ch_len) } else { None }
                };
                match close {
                    Some(e) => {
                        lx.push(s, e, Tok::String);
                        lx.i = e;
                    }
                    None => {
                        let e = lx.ident_end(s + 1);
                        lx.push(s, e.max(s + 1), Tok::Variable);
                        lx.i = e.max(s + 1);
                    }
                }
                continue;
            }
            // Every other generic language has single-quoted strings or chars.
            let (e, _) = lx.string_end(s + 1, b'\'', !sp.sq_doubled, sp.sq_doubled);
            lx.push(s, e, Tok::String);
            lx.i = e;
            continue;
        }
        if c == b'`' && sp.backtick_multiline {
            lx.i += 1;
            let st = continue_state(lx, &sp, ST_BACKTICK);
            fix_start(lx, s);
            if st != 0 {
                return st;
            }
            continue;
        }
        if c.is_ascii_digit() || (c == b'.' && lx.peek(1).is_ascii_digit() && (s == 0 || !is_ident(b[s - 1]))) {
            let e = lx.number_end(s);
            lx.push(s, e, Tok::Number);
            lx.i = e;
            continue;
        }
        if sp.dollar_vars && c == b'$' {
            let e = if lx.peek(1) == b'{' {
                b[s..].iter().position(|&c| c == b'}').map(|p| s + p + 1).unwrap_or(b.len())
            } else {
                let mut e = lx.ident_end(s + 1);
                if sp.dash_params {
                    // $env:Path, $script:x
                    if e < b.len() && b[e] == b':' && lx.ident_end(e + 1) > e + 1 {
                        e = lx.ident_end(e + 1);
                    }
                }
                e.max(s + 1)
            };
            let w = std::str::from_utf8(&b[s..e]).unwrap_or("");
            let tok = if in_list(sp.constants, w, true) { Tok::Constant } else { Tok::Variable };
            lx.push(s, e, tok);
            lx.i = e;
            continue;
        }
        if sp.decorators && c == b'@' && lx.peek(1) != 0 && is_ident_start(lx.peek(1)) {
            let mut e = lx.ident_end(s + 1);
            while e < b.len() && b[e] == b'.' && e + 1 < b.len() && is_ident_start(b[e + 1]) {
                e = lx.ident_end(e + 1);
            }
            lx.push(s, e, Tok::Attribute);
            lx.i = e;
            continue;
        }
        if sp.dash_params && c == b'-' && is_ident_start(lx.peek(1)) && (s == 0 || matches!(b[s - 1], b' ' | b'\t' | b'(')) {
            let e = lx.ident_end(s + 1);
            let w = std::str::from_utf8(&b[s..e]).unwrap_or("");
            lx.push(s, e, if in_list(sp.keywords, w, true) { Tok::Keyword } else { Tok::Attribute });
            lx.i = e;
            continue;
        }
        if is_ident_start(c) {
            let mut e = lx.ident_end(s);
            let w = std::str::from_utf8(&b[s..e]).unwrap_or("");
            // String prefixes: r"..", b'..', f"..", L"..", u8"..".
            if e < b.len() && (b[e] == b'"' || b[e] == b'\'') && sp.string_prefixes.contains(&w) && !(sp.rust_lifetimes && b[e] == b'\'' && w != "b") {
                lx.i = e;
                continue_prefix(lx, &sp, s);
                if let Some(st) = pending_state(lx) {
                    return st;
                }
                continue;
            }
            if sp.dash_params && e < b.len() && b[e] == b'-' && w.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                // Verb-Noun cmdlet.
                let e2 = lx.ident_end(e + 1);
                if e2 > e + 1 {
                    lx.push(s, e2, Tok::Function);
                    lx.i = e2;
                    continue;
                }
            }
            let tok = if in_list(sp.keywords, w, sp.case_insensitive) {
                Tok::Keyword
            } else if in_list(sp.types, w, sp.case_insensitive) {
                Tok::Type
            } else if in_list(sp.constants, w, sp.case_insensitive) {
                Tok::Constant
            } else {
                let mut j = e;
                if sp.macros_bang && j < b.len() && b[j] == b'!' && b.get(j + 1) != Some(&b'=') {
                    e += 1;
                    j = e;
                    lx.push(s, e, Tok::Function);
                    lx.i = e;
                    let _ = j;
                    continue;
                }
                while j < b.len() && b[j] == b' ' {
                    j += 1;
                }
                if j < b.len() && b[j] == b'(' { Tok::Function } else { Tok::Normal }
            };
            lx.push(s, e, tok);
            lx.i = e;
            continue;
        }
        if is_punct(c) {
            let mut e = s + 1;
            while e < b.len() && is_punct(b[e]) && !sp.line_comments.iter().any(|p| b[e..].starts_with(p.as_bytes())) {
                e += 1;
            }
            lx.push(s, e, Tok::Punct);
            lx.i = e;
            continue;
        }
        lx.i += 1;
    }
    0
}

thread_local! {
    static PENDING: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

fn pending_state(_lx: &Lx) -> Option<u8> {
    let s = PENDING.with(|p| p.replace(0));
    if s != 0 { Some(s) } else { None }
}

/// Handles a prefixed string literal; a multi-line one leaves its state in PENDING.
fn continue_prefix(lx: &mut Lx, sp: &Spec, s: usize) {
    let b = lx.b;
    let q = b[lx.i];
    if sp.triple_quotes && b[lx.i..].starts_with(if q == b'"' { b"\"\"\"" } else { b"'''" }) {
        lx.i += 3;
        let st = continue_state(lx, sp, if q == b'"' { ST_TRIPLE_DQ } else { ST_TRIPLE_SQ });
        fix_start(lx, s);
        PENDING.with(|p| p.set(st));
        return;
    }
    if sp.multiline_dq && q == b'"' {
        lx.i += 1;
        let st = continue_state(lx, sp, ST_DQ);
        fix_start(lx, s);
        PENDING.with(|p| p.set(st));
        return;
    }
    let raw = std::str::from_utf8(&b[s..lx.i]).unwrap_or("").to_ascii_lowercase().contains('r');
    let (e, _) = lx.string_end(lx.i + 1, q, !raw, false);
    lx.push(s, e, Tok::String);
    lx.i = e;
}

/// Extends the last pushed span back to `s` (the construct's opening delimiter).
fn fix_start(lx: &mut Lx, s: usize) {
    if let Some(l) = lx.out.last_mut()
        && (l.start as usize) >= s
    {
        l.start = s as u32;
        // Merge with a previous span of the same token that now touches it.
        let n = lx.out.len();
        if n >= 2 && lx.out[n - 2].end as usize == s && lx.out[n - 2].tok == lx.out[n - 1].tok {
            let last = lx.out.pop().unwrap();
            lx.out.last_mut().unwrap().end = last.end;
        }
    } else {
        // Nothing was pushed (empty construct): colour the delimiter itself.
        let e = lx.i;
        lx.push(s, e, Tok::String);
    }
}

// ---------------------------------------------------------------- JSON

fn lex_json(lx: &mut Lx) -> u8 {
    let b = lx.b;
    while lx.i < b.len() {
        let s = lx.i;
        let c = b[s];
        if lx.at("//") {
            lx.rest(Tok::Comment);
            break;
        }
        if lx.at("/*") {
            let e = lx.find_from(s + 2, b"*/").unwrap_or(b.len());
            lx.push(s, e, Tok::Comment);
            lx.i = e;
            continue;
        }
        match c {
            b'"' => {
                let (e, _) = lx.string_end(s + 1, b'"', true, false);
                let mut j = e;
                while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
                    j += 1;
                }
                let tok = if j < b.len() && b[j] == b':' { Tok::Attribute } else { Tok::String };
                lx.push(s, e, tok);
                lx.i = e;
            }
            b'-' | b'0'..=b'9' => {
                let e = lx.number_end(s + 1);
                lx.push(s, e, Tok::Number);
                lx.i = e;
            }
            b't' | b'f' | b'n' => {
                let e = lx.ident_end(s);
                let w = &b[s..e];
                if w == b"true" || w == b"false" || w == b"null" {
                    lx.push(s, e, Tok::Constant);
                }
                lx.i = e.max(s + 1);
            }
            b'{' | b'}' | b'[' | b']' | b':' | b',' => {
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            _ => lx.i += 1,
        }
    }
    0
}

// ---------------------------------------------------------------- XML / HTML

const M_COMMENT: u8 = 1;
const M_TAG: u8 = 2;
const M_ATTR_DQ: u8 = 3;
const M_ATTR_SQ: u8 = 4;
const M_CDATA: u8 = 5;
const M_SCRIPT: u8 = 0x80;
const M_STYLE: u8 = 0x40;

fn lex_markup(lx: &mut Lx, mut state: u8, html: bool) -> u8 {
    let b = lx.b;
    // Embedded script/style: lex until the closing tag with the JS/CSS lexer.
    if html && state & (M_SCRIPT | M_STYLE) != 0 {
        let script = state & M_SCRIPT != 0;
        let close = if script { "</script" } else { "</style" };
        let lower: Vec<u8> = b.to_ascii_lowercase();
        let end = lower.windows(close.len()).position(|w| w == close.as_bytes());
        let seg_end = end.unwrap_or(b.len());
        let seg = std::str::from_utf8(&b[..seg_end]).unwrap_or("");
        let sub = state & 0x3F;
        let mut spans = Vec::new();
        let new_sub = lex_line(if script { Lang::JavaScript } else { Lang::Css }, seg, sub, &mut spans);
        lx.out.extend(spans);
        match end {
            None => return (state & 0xC0) | (new_sub & 0x3F),
            Some(p) => {
                lx.i = p;
                state = 0;
            }
        }
    }
    let mut st = state & 0x3F;
    while lx.i < b.len() {
        let s = lx.i;
        match st {
            M_COMMENT => {
                match lx.find_from(s, b"-->") {
                    Some(e) => {
                        lx.push(s, e, Tok::Comment);
                        lx.i = e;
                        st = 0;
                    }
                    None => {
                        lx.rest(Tok::Comment);
                    }
                }
                continue;
            }
            M_CDATA => {
                match lx.find_from(s, b"]]>") {
                    Some(e) => {
                        lx.push(s, e, Tok::String);
                        lx.i = e;
                        st = 0;
                    }
                    None => lx.rest(Tok::String),
                }
                continue;
            }
            M_ATTR_DQ | M_ATTR_SQ => {
                let q = if st == M_ATTR_DQ { b'"' } else { b'\'' };
                let (e, closed) = lx.string_end(s, q, false, false);
                lx.push(s, e, Tok::String);
                lx.i = e;
                st = if closed { M_TAG } else { st };
                continue;
            }
            M_TAG => {
                let c = b[s];
                if c == b'>' || lx.at("/>") || lx.at("?>") {
                    let e = if c == b'>' { s + 1 } else { s + 2 };
                    lx.push(s, e, Tok::Tag);
                    lx.i = e;
                    st = 0;
                    if html {
                        // Entering <script> or <style>?
                        let before = std::str::from_utf8(&b[..s]).unwrap_or("").to_ascii_lowercase();
                        if let Some(p) = before.rfind('<') {
                            let name: String = before[p + 1..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
                            if c == b'>' && (name == "script" || name == "style") {
                                let mode = if name == "script" { M_SCRIPT } else { M_STYLE };
                                return lex_markup_embedded(lx, e, mode);
                            }
                        }
                    }
                } else if c == b'"' {
                    lx.i += 1;
                    st = M_ATTR_DQ;
                    lx.push(s, s + 1, Tok::String);
                } else if c == b'\'' {
                    lx.i += 1;
                    st = M_ATTR_SQ;
                    lx.push(s, s + 1, Tok::String);
                } else if is_ident_start(c) {
                    let mut e = s;
                    while e < b.len() && (is_ident(b[e]) || b[e] == b'-' || b[e] == b':' || b[e] == b'.') {
                        e += 1;
                    }
                    lx.push(s, e, Tok::Attribute);
                    lx.i = e;
                } else if c == b'=' {
                    lx.push(s, s + 1, Tok::Punct);
                    lx.i += 1;
                } else {
                    lx.i += 1;
                }
                continue;
            }
            _ => {}
        }
        // Text content.
        let c = b[s];
        if lx.at("<!--") {
            lx.i += 4;
            st = M_COMMENT;
            lx.push(s, s + 4, Tok::Comment);
        } else if lx.at("<![CDATA[") {
            lx.i += 9;
            st = M_CDATA;
            lx.push(s, s + 9, Tok::Keyword);
        } else if c == b'<' && (lx.peek(1) == b'/' || lx.peek(1) == b'?' || lx.peek(1) == b'!' || is_ident_start(lx.peek(1))) {
            let mut e = s + 1;
            if matches!(b[e], b'/' | b'?' | b'!') {
                e += 1;
            }
            while e < b.len() && (is_ident(b[e]) || b[e] == b'-' || b[e] == b':' || b[e] == b'.') {
                e += 1;
            }
            lx.push(s, e, Tok::Tag);
            lx.i = e;
            st = M_TAG;
        } else if c == b'&' {
            let e = b[s..].iter().take(12).position(|&c| c == b';').map(|p| s + p + 1).unwrap_or(s + 1);
            lx.push(s, e, Tok::Escape);
            lx.i = e;
        } else {
            lx.i += 1;
        }
    }
    st
}

fn lex_markup_embedded(lx: &mut Lx, from: usize, mode: u8) -> u8 {
    let b = lx.b;
    let rest = &b[from..];
    let close = if mode == M_SCRIPT { "</script" } else { "</style" };
    let lower: Vec<u8> = rest.to_ascii_lowercase();
    let end = lower.windows(close.len()).position(|w| w == close.as_bytes());
    let seg_end = end.unwrap_or(rest.len());
    let seg = std::str::from_utf8(&rest[..seg_end]).unwrap_or("");
    let mut spans = Vec::new();
    let sub = lex_line(if mode == M_SCRIPT { Lang::JavaScript } else { Lang::Css }, seg, 0, &mut spans);
    for sp in spans {
        lx.out.push(Span { start: sp.start + from as u32, end: sp.end + from as u32, tok: sp.tok });
    }
    match end {
        None => mode | (sub & 0x3F),
        Some(p) => {
            // Continue HTML after the embedded part.
            let mut out2 = Vec::new();
            let tail = std::str::from_utf8(&rest[p..]).unwrap_or("");
            let st = lex_line(Lang::Html, tail, 0, &mut out2);
            for sp in out2 {
                lx.out.push(Span { start: sp.start + (from + p) as u32, end: sp.end + (from + p) as u32, tok: sp.tok });
            }
            lx.i = b.len();
            st
        }
    }
}

// ---------------------------------------------------------------- CSS / SCSS / Less

fn lex_css(lx: &mut Lx, state: u8) -> u8 {
    // state: bit0 = in block comment, bits 1..7 = brace depth.
    let mut in_comment = state & 1 != 0;
    let mut depth = (state >> 1) as i32;
    let b = lx.b;
    while lx.i < b.len() {
        let s = lx.i;
        if in_comment {
            match lx.find_from(s, b"*/") {
                Some(e) => {
                    lx.push(s, e, Tok::Comment);
                    lx.i = e;
                    in_comment = false;
                }
                None => lx.rest(Tok::Comment),
            }
            continue;
        }
        let c = b[s];
        if lx.at("/*") {
            lx.i += 2;
            lx.push(s, s + 2, Tok::Comment);
            in_comment = true;
            continue;
        }
        if lx.at("//") && (s == 0 || b[s - 1] != b':') {
            lx.rest(Tok::Comment);
            break;
        }
        match c {
            b'{' => {
                depth += 1;
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            b'}' => {
                depth = (depth - 1).max(0);
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            b'"' | b'\'' => {
                let (e, _) = lx.string_end(s + 1, c, true, false);
                lx.push(s, e, Tok::String);
                lx.i = e;
            }
            b'@' | b'$' => {
                let mut e = s + 1;
                while e < b.len() && (is_ident(b[e]) || b[e] == b'-') {
                    e += 1;
                }
                lx.push(s, e, if c == b'@' { Tok::Keyword } else { Tok::Variable });
                lx.i = e;
            }
            b'#' if depth > 0 => {
                let e = lx.ident_end(s + 1);
                lx.push(s, e, Tok::Number);
                lx.i = e;
            }
            b'#' | b'.' if depth == 0 || (depth > 0 && !lx.peek(1).is_ascii_digit()) && is_ident_start(lx.peek(1)) => {
                let mut e = s + 1;
                while e < b.len() && (is_ident(b[e]) || b[e] == b'-') {
                    e += 1;
                }
                lx.push(s, e, Tok::Type);
                lx.i = e;
            }
            b'0'..=b'9' => {
                let mut e = lx.number_end(s);
                while e < b.len() && (b[e] == b'%') {
                    e += 1;
                }
                lx.push(s, e, Tok::Number);
                lx.i = e;
            }
            b'-' if lx.peek(1).is_ascii_digit() => {
                let e = lx.number_end(s + 1);
                lx.push(s, e, Tok::Number);
                lx.i = e;
            }
            _ if is_ident_start(c) || c == b'-' => {
                let mut e = s;
                while e < b.len() && (is_ident(b[e]) || b[e] == b'-') {
                    e += 1;
                }
                let mut j = e;
                while j < b.len() && b[j] == b' ' {
                    j += 1;
                }
                let tok = if depth > 0 && j < b.len() && b[j] == b':' && !b[e..].contains(&b'{') {
                    Tok::Attribute
                } else if depth == 0 {
                    Tok::Tag
                } else if j < b.len() && b[j] == b'(' {
                    Tok::Function
                } else {
                    Tok::Normal
                };
                lx.push(s, e, tok);
                lx.i = e;
            }
            b':' | b';' | b',' | b'>' | b'+' | b'~' | b'(' | b')' => {
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            _ => lx.i += 1,
        }
    }
    (in_comment as u8) | ((depth.min(127) as u8) << 1)
}

// ---------------------------------------------------------------- YAML

fn lex_yaml(lx: &mut Lx, state: u8) -> u8 {
    let b = lx.b;
    let indent = b.iter().take_while(|&&c| c == b' ').count();
    // Block scalar continuation: state = 0x80 | parent indent.
    if state & 0x80 != 0 {
        let parent = (state & 0x7F) as usize;
        if indent > parent || b.iter().all(|&c| c == b' ') {
            lx.rest(Tok::String);
            return state;
        }
    }
    let mut next = 0u8;
    lx.i = indent;
    if lx.at("---") || lx.at("...") {
        lx.push(indent, indent + 3, Tok::Keyword);
        lx.i += 3;
    }
    while lx.i < b.len() {
        let s = lx.i;
        let c = b[s];
        match c {
            b'#' if s == 0 || b[s - 1] == b' ' => {
                lx.rest(Tok::Comment);
            }
            b'-' if b.get(s + 1).is_none_or(|&n| n == b' ') => {
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            b'"' | b'\'' => {
                let (e, _) = lx.string_end(s + 1, c, c == b'"', c == b'\'');
                let is_key = b[e..].starts_with(b":");
                lx.push(s, e, if is_key { Tok::Attribute } else { Tok::String });
                lx.i = e;
            }
            b'&' | b'*' if lx.peek(1) != b' ' && lx.peek(1) != 0 => {
                let mut e = s + 1;
                while e < b.len() && !matches!(b[e], b' ' | b',' | b']' | b'}') {
                    e += 1;
                }
                lx.push(s, e, Tok::Variable);
                lx.i = e;
            }
            b'!' => {
                let e = b[s..].iter().position(|&c| c == b' ').map(|p| s + p).unwrap_or(b.len());
                lx.push(s, e, Tok::Type);
                lx.i = e;
            }
            b'|' | b'>' if b[s + 1..].iter().all(|&c| matches!(c, b'-' | b'+' | b'0'..=b'9' | b' ')) || b[s + 1..].windows(2).any(|w| w == b" #") => {
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
                next = 0x80 | (indent.min(127) as u8);
            }
            b'[' | b']' | b'{' | b'}' | b',' => {
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            b' ' | b'\t' => lx.i += 1,
            _ => {
                // A plain scalar up to " #", ": " (key) or a flow indicator.
                let mut e = s;
                while e < b.len() {
                    if b[e] == b':' && (e + 1 == b.len() || b[e + 1] == b' ') {
                        break;
                    }
                    if b[e] == b' ' && b.get(e + 1) == Some(&b'#') {
                        break;
                    }
                    if matches!(b[e], b',' | b']' | b'}') && b[..s].iter().any(|&c| c == b'[' || c == b'{') {
                        break;
                    }
                    e += 1;
                }
                let word = std::str::from_utf8(&b[s..e]).unwrap_or("").trim_end();
                let we = s + word.len();
                if e < b.len() && b[e] == b':' {
                    lx.push(s, we, Tok::Attribute);
                    lx.push(e, e + 1, Tok::Punct);
                    lx.i = e + 1;
                } else {
                    let tok = match word {
                        "true" | "false" | "True" | "False" | "TRUE" | "FALSE" | "null" | "Null" | "NULL" | "~" | "yes" | "no" => Tok::Constant,
                        w if w.parse::<f64>().is_ok() || w.starts_with("0x") || w == ".inf" || w == ".nan" => Tok::Number,
                        _ => Tok::Normal,
                    };
                    lx.push(s, we, tok);
                    lx.i = e.max(s + 1);
                }
            }
        }
    }
    next
}

// ---------------------------------------------------------------- TOML

fn lex_toml(lx: &mut Lx, state: u8) -> u8 {
    let b = lx.b;
    if state == ST_TRIPLE_DQ || state == ST_TRIPLE_SQ {
        let pat: &[u8] = if state == ST_TRIPLE_DQ { b"\"\"\"" } else { b"'''" };
        match lx.find_from(0, pat) {
            Some(e) => {
                lx.push(0, e, Tok::String);
                lx.i = e;
            }
            None => {
                lx.rest(Tok::String);
                return state;
            }
        }
    }
    let first = b.iter().position(|&c| c != b' ' && c != b'\t');
    if state == 0
        && let Some(f) = first
        && b[f] == b'['
    {
        let e = b.iter().rposition(|&c| c == b']').map(|p| p + 1).unwrap_or(b.len());
        lx.push(f, e, Tok::Tag);
        lx.i = e;
    }
    let mut seen_eq = b[..lx.i].contains(&b'=') || lx.i > 0;
    while lx.i < b.len() {
        let s = lx.i;
        let c = b[s];
        match c {
            b'#' => {
                lx.rest(Tok::Comment);
            }
            b'"' | b'\'' => {
                let triple: &[u8] = if c == b'"' { b"\"\"\"" } else { b"'''" };
                if b[s..].starts_with(triple) {
                    match lx.find_from(s + 3, triple) {
                        Some(e) => {
                            lx.push(s, e, Tok::String);
                            lx.i = e;
                        }
                        None => {
                            lx.rest(Tok::String);
                            return if c == b'"' { ST_TRIPLE_DQ } else { ST_TRIPLE_SQ };
                        }
                    }
                } else {
                    let (e, _) = lx.string_end(s + 1, c, c == b'"', false);
                    lx.push(s, e, if seen_eq { Tok::String } else { Tok::Attribute });
                    lx.i = e;
                }
            }
            b'=' => {
                seen_eq = true;
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            b'[' | b']' | b'{' | b'}' | b',' | b'.' => {
                if c == b'{' {
                    seen_eq = false;
                }
                if c == b',' && b[..s].contains(&b'{') {
                    seen_eq = false;
                }
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            b' ' | b'\t' => lx.i += 1,
            _ => {
                let mut e = s;
                while e < b.len() && !matches!(b[e], b' ' | b'\t' | b'=' | b',' | b']' | b'}' | b'#' | b'[' | b'{') && !(b[e] == b'.' && !seen_eq) {
                    e += 1;
                }
                let e = e.max(s + 1);
                let w = std::str::from_utf8(&b[s..e]).unwrap_or("");
                let tok = if !seen_eq {
                    Tok::Attribute
                } else if w == "true" || w == "false" {
                    Tok::Constant
                } else if w.starts_with(|c: char| c.is_ascii_digit() || c == '+' || c == '-') || w == "inf" || w == "nan" {
                    Tok::Number
                } else {
                    Tok::Normal
                };
                lx.push(s, e, tok);
                lx.i = e;
            }
        }
    }
    0
}

// ---------------------------------------------------------------- INI

fn lex_ini(lx: &mut Lx) -> u8 {
    let b = lx.b;
    let f = b.iter().position(|&c| c != b' ' && c != b'\t').unwrap_or(b.len());
    if f >= b.len() {
        return 0;
    }
    lx.i = f;
    match b[f] {
        b';' | b'#' => lx.rest(Tok::Comment),
        b'[' => lx.rest(Tok::Tag),
        _ => {
            let eq = b.iter().position(|&c| c == b'=' || c == b':');
            if let Some(p) = eq {
                lx.push(f, p, Tok::Attribute);
                lx.push(p, p + 1, Tok::Punct);
                let v = p + 1 + b[p + 1..].iter().take_while(|&&c| c == b' ').count();
                let val = std::str::from_utf8(&b[v..]).unwrap_or("").trim_end();
                let tok = if val.starts_with('"') {
                    Tok::String
                } else if val.parse::<f64>().is_ok() {
                    Tok::Number
                } else if matches!(val.to_ascii_lowercase().as_str(), "true" | "false" | "yes" | "no" | "on" | "off") {
                    Tok::Constant
                } else {
                    Tok::String
                };
                lx.push(v, v + val.len(), tok);
            }
        }
    }
    0
}

// ---------------------------------------------------------------- Markdown

const MD_FENCE_BACKTICK: u8 = 1;
const MD_FENCE_TILDE: u8 = 2;
const MD_HTML_COMMENT: u8 = 4;

fn lex_markdown(lx: &mut Lx, state: u8) -> u8 {
    let b = lx.b;
    let t = std::str::from_utf8(b).unwrap_or("");
    let trimmed = t.trim_start();
    let ind = t.len() - trimmed.len();
    match state {
        MD_FENCE_BACKTICK | MD_FENCE_TILDE => {
            let fence = if state == MD_FENCE_BACKTICK { "```" } else { "~~~" };
            lx.rest(Tok::Code);
            return if trimmed.starts_with(fence) { 0 } else { state };
        }
        MD_HTML_COMMENT => {
            return match lx.find_from(0, b"-->") {
                Some(e) => {
                    lx.push(0, e, Tok::Comment);
                    lx.i = e;
                    md_inline(lx, e);
                    0
                }
                None => {
                    lx.rest(Tok::Comment);
                    state
                }
            };
        }
        _ => {}
    }
    if ind < 4 && (trimmed.starts_with("```") || trimmed.starts_with("~~~")) {
        lx.rest(Tok::Code);
        let closed_same_line = trimmed.starts_with("```") && trimmed[3..].contains("```");
        if closed_same_line {
            return 0;
        }
        return if trimmed.starts_with("```") { MD_FENCE_BACKTICK } else { MD_FENCE_TILDE };
    }
    if ind >= 4 && !trimmed.is_empty() {
        lx.rest(Tok::Code);
        return 0;
    }
    if ind < 4 && trimmed.starts_with('#') {
        let hashes = trimmed.bytes().take_while(|&c| c == b'#').count();
        if hashes <= 6 && (trimmed.len() == hashes || trimmed.as_bytes()[hashes] == b' ') {
            lx.rest(Tok::Heading);
            return 0;
        }
    }
    let tt = trimmed.trim_end();
    if tt.len() >= 3
        && (tt.chars().all(|c| c == '-' || c == ' ') || tt.chars().all(|c| c == '*' || c == ' ') || tt.chars().all(|c| c == '_' || c == ' ') || tt.chars().all(|c| c == '='))
        && tt.chars().filter(|c| !c.is_whitespace()).count() >= 3
    {
        lx.rest(Tok::Punct);
        return 0;
    }
    lx.i = ind;
    if trimmed.starts_with('>') {
        let mut e = ind;
        while e < b.len() && (b[e] == b'>' || b[e] == b' ') {
            e += 1;
        }
        lx.push(ind, e, Tok::Keyword);
        lx.i = e;
    }
    let rest = &b[lx.i..];
    let list_len = if rest.len() >= 2 && matches!(rest[0], b'-' | b'*' | b'+') && rest[1] == b' ' {
        2
    } else {
        let d = rest.iter().take_while(|c| c.is_ascii_digit()).count();
        if d > 0 && d < 10 && rest.len() > d + 1 && matches!(rest[d], b'.' | b')') && rest[d + 1] == b' ' { d + 2 } else { 0 }
    };
    if list_len > 0 {
        let s = lx.i;
        lx.push(s, s + list_len, Tok::Keyword);
        lx.i += list_len;
        if lx.at("[ ] ") || lx.at("[x] ") || lx.at("[X] ") {
            let s = lx.i;
            lx.push(s, s + 3, Tok::Keyword);
            lx.i += 3;
        }
    }
    if lx.at("<!--") && lx.find_from(lx.i, b"-->").is_none() {
        lx.rest(Tok::Comment);
        return MD_HTML_COMMENT;
    }
    let from = lx.i;
    md_inline(lx, from);
    0
}

fn md_inline(lx: &mut Lx, from: usize) {
    let b = lx.b;
    lx.i = from;
    while lx.i < b.len() {
        let s = lx.i;
        let c = b[s];
        match c {
            b'\\' if s + 1 < b.len() && b[s + 1].is_ascii_punctuation() => {
                lx.push(s, s + 2, Tok::Escape);
                lx.i += 2;
            }
            b'`' => {
                let n = b[s..].iter().take_while(|&&c| c == b'`').count();
                let fence = vec![b'`'; n];
                match lx.find_from(s + n, &fence) {
                    Some(e) => {
                        lx.push(s, e, Tok::Code);
                        lx.i = e;
                    }
                    None => lx.i += n,
                }
            }
            b'*' | b'_' => {
                let n = b[s..].iter().take_while(|&&x| x == c).count().min(3);
                let delim = vec![c; n];
                let ok_open = s + n < b.len() && b[s + n] != b' ' && (c == b'*' || s == 0 || !b[s - 1].is_ascii_alphanumeric());
                if ok_open
                    && let Some(e) = lx.find_from(s + n, &delim)
                    && e - n > s + n
                    && b[e - n - 1] != b' '
                {
                    lx.push(s, e, Tok::Emphasis);
                    lx.i = e;
                } else {
                    lx.i += n;
                }
            }
            b'~' if lx.peek(1) == b'~' => match lx.find_from(s + 2, b"~~") {
                Some(e) => {
                    lx.push(s, e, Tok::Comment);
                    lx.i = e;
                }
                None => lx.i += 2,
            },
            b'!' | b'[' => {
                let open = if c == b'!' { s + 1 } else { s };
                if b.get(open) != Some(&b'[') {
                    lx.i += 1;
                    continue;
                }
                let Some(close) = b[open..].iter().position(|&c| c == b']').map(|p| open + p) else {
                    lx.i += 1;
                    continue;
                };
                let mut e = close + 1;
                if b.get(e) == Some(&b'(') {
                    e = b[e..].iter().position(|&c| c == b')').map(|p| e + p + 1).unwrap_or(b.len());
                } else if b.get(e) == Some(&b'[') {
                    e = b[e..].iter().position(|&c| c == b']').map(|p| e + p + 1).unwrap_or(b.len());
                } else if b.get(e) == Some(&b':') {
                    lx.push(s, e + 1, Tok::Link);
                    lx.rest(Tok::String);
                    continue;
                }
                lx.push(s, e, Tok::Link);
                lx.i = e;
            }
            b'<' => {
                let e = b[s..].iter().position(|&c| c == b'>').map(|p| s + p + 1);
                match e {
                    Some(e) if b[s + 1..e - 1].iter().all(|&c| c != b' ') && e > s + 2 => {
                        let inner = &b[s + 1..e - 1];
                        let tok = if inner.windows(3).any(|w| w == b"://") || inner.contains(&b'@') { Tok::Link } else { Tok::Tag };
                        lx.push(s, e, tok);
                        lx.i = e;
                    }
                    _ => lx.i += 1,
                }
            }
            b'h' if lx.at("http://") || lx.at("https://") => {
                let e = b[s..].iter().position(|&c| c == b' ' || c == b')' || c == b'>').map(|p| s + p).unwrap_or(b.len());
                lx.push(s, e, Tok::Link);
                lx.i = e;
            }
            _ => lx.i += 1,
        }
    }
}

// ---------------------------------------------------------------- CSV / TSV

const CSV_COLORS: [Tok; 6] = [Tok::Normal, Tok::Keyword, Tok::String, Tok::Number, Tok::Type, Tok::Function];

fn lex_csv(lx: &mut Lx, state: u8, delim: u8) -> u8 {
    // state: bit7 = inside a quoted field; low bits = column index.
    let mut in_q = state & 0x80 != 0;
    let mut col = (state & 0x7F) as usize;
    let b = lx.b;
    let mut start = 0;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if in_q {
            if c == b'"' {
                if b.get(i + 1) == Some(&b'"') {
                    i += 2;
                    continue;
                }
                in_q = false;
            }
            i += 1;
            continue;
        }
        if c == b'"' {
            in_q = true;
        } else if c == delim {
            lx.push(start, i, CSV_COLORS[col % CSV_COLORS.len()]);
            lx.push(i, i + 1, Tok::Punct);
            col += 1;
            start = i + 1;
        }
        i += 1;
    }
    lx.push(start, b.len(), CSV_COLORS[col % CSV_COLORS.len()]);
    if in_q { 0x80 | (col.min(127) as u8) } else { 0 }
}

// ---------------------------------------------------------------- Batch

fn lex_batch(lx: &mut Lx) -> u8 {
    const KW: &[&str] = &[
        "echo",
        "set",
        "if",
        "else",
        "goto",
        "call",
        "for",
        "in",
        "do",
        "exit",
        "not",
        "exist",
        "defined",
        "errorlevel",
        "setlocal",
        "endlocal",
        "shift",
        "pushd",
        "popd",
        "cd",
        "chdir",
        "copy",
        "del",
        "move",
        "md",
        "mkdir",
        "rd",
        "rmdir",
        "start",
        "title",
        "pause",
        "cls",
        "type",
        "equ",
        "neq",
        "lss",
        "leq",
        "gtr",
        "geq",
        "nul",
        "off",
        "on",
        "enabledelayedexpansion",
        "enableextensions",
    ];
    let b = lx.b;
    let f = b.iter().position(|&c| c != b' ' && c != b'\t' && c != b'@').unwrap_or(b.len());
    let rest_lower: Vec<u8> = b[f..].iter().take(4).map(|c| c.to_ascii_lowercase()).collect();
    if rest_lower.starts_with(b"rem") && (b.len() == f + 3 || matches!(b.get(f + 3), Some(b' ' | b'\t'))) || b[f..].starts_with(b"::") {
        lx.i = f;
        lx.rest(Tok::Comment);
        return 0;
    }
    if b.get(f) == Some(&b':') {
        lx.i = f;
        lx.rest(Tok::Function);
        return 0;
    }
    while lx.i < b.len() {
        let s = lx.i;
        let c = b[s];
        match c {
            b'%' => {
                let e = if lx.peek(1) == b'%' {
                    s + 3.min(b.len() - s)
                } else if lx.peek(1).is_ascii_digit() || lx.peek(1) == b'~' {
                    let mut e = s + 1;
                    while e < b.len() && (b[e] == b'~' || b[e].is_ascii_alphabetic()) && e < s + 8 {
                        e += 1;
                    }
                    (e + 1).min(b.len())
                } else {
                    b[s + 1..].iter().position(|&c| c == b'%').map(|p| s + p + 2).unwrap_or(s + 1)
                };
                lx.push(s, e, Tok::Variable);
                lx.i = e;
            }
            b'!' => {
                let e = b[s + 1..].iter().position(|&c| c == b'!').map(|p| s + p + 2).filter(|e| *e > s + 2).unwrap_or(s + 1);
                if e > s + 1 {
                    lx.push(s, e, Tok::Variable);
                }
                lx.i = e;
            }
            b'"' => {
                let (e, _) = lx.string_end(s + 1, b'"', false, false);
                lx.push(s, e, Tok::String);
                lx.i = e;
            }
            b'@' | b'|' | b'&' | b'>' | b'<' | b'(' | b')' | b'=' => {
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            b'0'..=b'9' if s == 0 || !is_ident(b[s - 1]) => {
                let e = lx.number_end(s);
                lx.push(s, e, Tok::Number);
                lx.i = e;
            }
            _ if is_ident_start(c) => {
                let e = lx.ident_end(s);
                let w = std::str::from_utf8(&b[s..e]).unwrap_or("");
                if in_list(KW, w, true) {
                    lx.push(s, e, Tok::Keyword);
                }
                lx.i = e;
            }
            b'/' if is_ident_start(lx.peek(1)) => {
                let e = lx.ident_end(s + 1);
                lx.push(s, e, Tok::Attribute);
                lx.i = e;
            }
            _ => lx.i += 1,
        }
    }
    0
}
