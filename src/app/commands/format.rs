//! Document format commands: indentation, line endings, encodings, and conversions.

use crate::app::{App, logic};
use crate::encoding::{Encoding, LineEnding};
use crate::shortcuts::Command;

impl App {
    /// Runs a format command; commands of other areas are ignored.
    pub fn exec_format(&mut self, c: Command) {
        use Command::*;
        match c {
            ConvertJson | ConvertYaml | ConvertXml | ConvertCsv | ConvertTsv | ConvertToml => self.start_convert(c),
            EolCrlf => self.convert_line_endings(LineEnding::CrLf),
            EolLf => self.convert_line_endings(LineEnding::Lf),
            EolCr => self.convert_line_endings(LineEnding::Cr),
            EncUtf8 => self.set_save_encoding(Encoding::Utf8),
            EncUtf8Bom => self.set_save_encoding(Encoding::Utf8Bom),
            EncUtf16Le => self.set_save_encoding(Encoding::Utf16LeBom),
            EncUtf16Be => self.set_save_encoding(Encoding::Utf16BeBom),
            EncAnsi => self.set_save_encoding(Encoding::Windows1252),
            IndentSpaces | IndentTabs => {
                let size = self.doc().editor.tab_width;
                self.set_indent(Some((c == IndentSpaces, size)));
            }
            IndentSize2 => self.set_indent_size(2),
            IndentSize3 => self.set_indent_size(3),
            IndentSize4 => self.set_indent_size(4),
            IndentSize8 => self.set_indent_size(8),
            IndentDetect => self.detect_indent(),
            IndentDefault => self.set_indent(None),
            _ => {}
        }
    }

    fn convert_line_endings(&mut self, le: LineEnding) {
        self.doc_mut().line_ending = le;
        let s = le.as_str();
        self.edit_op(move |e| e.convert_line_endings(s));
        self.set_status(format!("Line endings converted to {}", le.name()));
    }

    /// The encoding used when saving. Changing it is a modification of the file.
    fn set_save_encoding(&mut self, enc: Encoding) {
        let d = self.doc_mut();
        if d.encoding == enc {
            return;
        }
        d.encoding = enc;
        if d.path.is_some() {
            d.recovered = true;
        }
        self.set_status(format!("Encoding set to {} (applies when saving)", enc.name()));
        self.update_title();
        self.schedule_checkpoint();
    }

    fn set_indent_size(&mut self, size: usize) {
        let spaces = self.doc().editor.insert_spaces;
        self.set_indent(Some((spaces, size)));
    }

    /// Indentation guessed from the first 2000 lines.
    fn detect_indent(&mut self) {
        let e = &self.doc().editor;
        let lines: Vec<String> = (0..e.line_count().min(2000)).map(|l| e.rope.line(l).to_string()).collect();
        match logic::detect_indent(lines.iter().map(|s| s.as_str()), self.settings.tab_width) {
            Some(found) => self.set_indent(Some(found)),
            None => self.set_status("No indented lines: the indentation is unchanged."),
        }
    }
}
