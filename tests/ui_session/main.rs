//! UI tests: tabs and sessions, crash recovery, closed-tab history, files on disk.
//! Every test uses its own temporary data folder.

use lightpad::editor::Selection;
use lightpad::platform::Answer;
use lightpad::shortcuts::Command;
use lightpad::testkit::{self, Prompt, TestApp};
use std::path::{Path, PathBuf};

mod files;
mod restart;

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p
}

fn files_dir(data: &Path) -> PathBuf {
    let d = data.join("files");
    std::fs::create_dir_all(&d).unwrap();
    d
}
