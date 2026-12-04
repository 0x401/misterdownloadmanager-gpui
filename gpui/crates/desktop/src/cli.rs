//! The GPUI build's command-line launcher, upstream's shape (`crates/cli/src/main.rs`):
//! the commands live in this build's program, `misterdownloadmanager-gpui --cli <arguments>`
//! ("one download engine shipped, not two"), and this launcher only starts it from its own
//! folder, on the same terminal, input and output (a file, a pipe), and ends with its exit
//! code. It links nothing of the engine but [`mdm_cli::FLAG`], so it stays small.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let json = args.iter().any(|a| a == "--json");
    let Some(program) = program() else {
        fail(
            json,
            "the GPUI program (misterdownloadmanager-gpui) isn't next to misterdownloadmanager-cli",
        )
    };
    let e = run(&program, args);
    fail(json, &format!("can't start {} ({e})", program.display()))
}

/// This build's program in the launcher's folder: the GPUI binary itself (the
/// dev tree, an installer's, a Mac app's Contents/MacOS), or the
/// `misterdownloadmanager` link the packager puts beside it; started through a
/// link, in the folder it points into.
fn program() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    [Some(exe.clone()), std::fs::canonicalize(&exe).ok()]
        .into_iter()
        .flatten()
        .flat_map(|e| {
            ["misterdownloadmanager-gpui", "misterdownloadmanager"]
                .map(|name| e.with_file_name(name))
        })
        .find(|p| p.is_file())
}

/// Linux and macOS: this process becomes the program (exec), so a terminal's Ctrl+C, a `kill`,
/// the process id and the exit code are the program's own. Returns only if it can't.
#[cfg(unix)]
fn run(program: &std::path::Path, args: Vec<OsString>) -> std::io::Error {
    use std::os::unix::process::CommandExt;
    Command::new(program).arg(mdm_cli::FLAG).args(args).exec()
}

/// Windows: the program runs as a child, on this console. Ctrl+C reaches both: the program pauses
/// its download and ends, and this launcher, which ignores it, waits for that and passes its exit
/// code on. Given this process's id (`--cli=<id>`), the program ends if the launcher is killed.
#[cfg(windows)]
fn run(program: &std::path::Path, args: Vec<OsString>) -> std::io::Error {
    // A handler that does nothing: Ctrl+C and Ctrl+Break don't end this process. Unlike
    // ignoring them outright, it isn't inherited by the program.
    let _ = ctrlc::set_handler(|| {});
    let launcher = format!("{}={}", mdm_cli::FLAG, std::process::id());
    match Command::new(program).arg(launcher).args(args).status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(e) => e,
    }
}

/// What failed, as the commands report it (`Error: …`, or `{"error": …}` with `--json`); exit 1.
fn fail(json: bool, why: &str) -> ! {
    if json {
        let mut s = String::from("{\"error\":\"");
        for c in why.chars() {
            match c {
                '"' => s.push_str("\\\""),
                '\\' => s.push_str("\\\\"),
                c if c < ' ' => s.push_str(&format!("\\u{:04x}", c as u32)),
                c => s.push(c),
            }
        }
        println!("{s}\"}}");
    } else {
        eprintln!("Error: {why}");
    }
    std::process::exit(1)
}
