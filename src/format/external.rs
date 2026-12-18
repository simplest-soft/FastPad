//! External formatters: a command that reads the text on stdin and writes the result.

use std::path::Path;

/// Runs an external formatter: the text goes to stdin, the result comes from stdout.
/// `{file}` in the command is replaced by the document's file name.
pub fn external(cmd: &str, text: &str, cwd: Option<&Path>, file_name: Option<&str>) -> Result<String, String> {
    let parts = crate::app::logic::split_command(cmd);
    let Some((prog, args)) = parts.split_first() else { return Err("The formatter command is empty.".into()) };
    let args: Vec<String> = args.iter().map(|a| a.replace("{file}", file_name.unwrap_or("untitled"))).collect();
    let path = if Path::new(prog).is_absolute() {
        std::path::PathBuf::from(prog)
    } else {
        match crate::platform::find_in_path(prog, std::env::var_os("PATH"), std::env::var_os("PATHEXT")) {
            Some(p) => p,
            // Tests answer process prompts for programs that are not installed.
            None if crate::platform::fake_program_queued() => std::path::PathBuf::from(prog),
            None => return Err(format!("The formatter \"{prog}\" was not found on PATH.")),
        }
    };
    crate::platform::run_filter(&path, &args, text, cwd, 30_000)
}
