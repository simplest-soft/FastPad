//! Document format commands: indentation, line endings, encodings, and conversions.

use crate::app::{App, logic};
use crate::encoding::{Encoding, LineEnding};
use crate::shortcuts::Command;

impl App {
    /// Runs a format command; commands of other areas are ignored.
    pub fn exec_format(&mut self, c: Command) {
        use Command::*;
        let _a = self.ws.docs.active();
        match c {
            ConvertJson | ConvertYaml | ConvertXml | ConvertCsv | ConvertTsv | ConvertToml => self.start_convert(c),
            EolCrlf | EolLf | EolCr => {
                let le = match c {
                    EolCrlf => LineEnding::CrLf,
                    EolLf => LineEnding::Lf,
                    _ => LineEnding::Cr,
                };
                self.doc_mut().line_ending = le;
                let s = le.as_str();
                self.edit_op(move |e| e.convert_line_endings(s));
                self.set_status(format!("Line endings converted to {}", le.name()));
            }
            EncUtf8 | EncUtf8Bom | EncUtf16Le | EncUtf16Be | EncAnsi => {
                let enc = match c {
                    EncUtf8 => Encoding::Utf8,
                    EncUtf8Bom => Encoding::Utf8Bom,
                    EncUtf16Le => Encoding::Utf16LeBom,
                    EncUtf16Be => Encoding::Utf16BeBom,
                    _ => Encoding::Windows1252,
                };
                let d = self.doc_mut();
                if d.encoding != enc {
                    d.encoding = enc;
                    // Changing the encoding is a modification of the file.
                    if d.path.is_some() {
                        d.recovered = true;
                    }
                    self.set_status(format!("Encoding set to {} (applies when saving)", enc.name()));
                    self.update_title();
                    self.schedule_checkpoint();
                }
            }
            IndentSpaces | IndentTabs => {
                let size = self.doc().editor.tab_width;
                self.set_indent(Some((c == IndentSpaces, size)));
            }
            IndentSize2 | IndentSize3 | IndentSize4 | IndentSize8 => {
                let size = match c {
                    IndentSize2 => 2,
                    IndentSize3 => 3,
                    IndentSize4 => 4,
                    _ => 8,
                };
                let spaces = self.doc().editor.insert_spaces;
                self.set_indent(Some((spaces, size)));
            }
            IndentDetect => {
                let e = &self.doc().editor;
                let lines: Vec<String> = (0..e.line_count().min(2000)).map(|l| e.rope.line(l).to_string()).collect();
                match logic::detect_indent(lines.iter().map(|s| s.as_str()), self.settings.tab_width) {
                    Some(found) => self.set_indent(Some(found)),
                    None => self.set_status("No indented lines: the indentation is unchanged."),
                }
            }
            IndentDefault => self.set_indent(None),
            _ => {}
        }
    }
}
