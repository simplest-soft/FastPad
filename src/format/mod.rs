//! Formatting: JSON (comments kept), XML/HTML, YAML indentation, brace-based reindent, and
//! external formatters configured in settings.json (`"formatters": {"python": "black -q -"}`).

mod external;
mod indent;
mod json;
mod xml;

pub use external::external;
pub use indent::{indent_structure, reindent_braces};
pub use json::json_format;
pub use xml::{xml_format, xml_minify};

use crate::app::work::FormatKind;
use crate::syntax::Lang;
use std::collections::BTreeMap;
use std::path::Path;

pub fn format_text(
    lang: Lang,
    text: &str,
    kind: FormatKind,
    indent: &str,
    formatters: &BTreeMap<String, String>,
    cwd: Option<&Path>,
    file_name: Option<&str>,
) -> Result<String, String> {
    if kind == FormatKind::Format
        && let Some(cmd) = formatters.get(lang.id())
    {
        return external(cmd, text, cwd, file_name);
    }
    match (lang, kind) {
        (Lang::Json, FormatKind::Minify) => json_format(text, ""),
        (Lang::Json, _) => json_format(text, indent),
        (Lang::Xml | Lang::Html, FormatKind::Minify) => xml_minify(text, lang == Lang::Html),
        (Lang::Xml | Lang::Html, _) => xml_format(text, indent, lang == Lang::Html),
        (Lang::Yaml, FormatKind::Minify) => Err("Minify is available for JSON, XML and HTML.".into()),
        // YAML cannot be indented with tabs: two spaces then.
        (Lang::Yaml, _) => Ok(indent_structure(text, if indent.starts_with(' ') { indent } else { "  " }, true)),
        (_, FormatKind::Minify) => Err("Minify is available for JSON, XML and HTML.".into()),
        (l, _) if l.is_brace_language() || l == Lang::Css => Ok(reindent_braces(l, text, indent)),
        (Lang::Python, FormatKind::Reindent) => Ok(indent_structure(text, indent, false)),
        (l, FormatKind::Reindent) => Err(format!("Reindent is not available for {}.", l.name())),
        (l, FormatKind::Format) => Err(format!(
            "There is no built-in formatter for {}.\n\nAdd an external one to settings.json, for example:\n\"formatters\": {{ \"{}\": \"program --args\" }}",
            l.name(),
            l.id()
        )),
    }
}
