//! Text to the system clipboard (spec 10 §3.10, and spec 11 §3.4's export in task 4.6.3), with no new
//! crate: a page has `navigator.clipboard` through `web-sys`, and native pipes to the tool each system
//! ships. A machine with none gets an error, which the caller shows.
//!
//! A headless run holds the text instead, so that tests read it back and never overwrite what the
//! person running them has copied.

use bevy::prelude::Resource;

/// Where copied text goes.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub enum Clipboard {
    System,
    /// What was last copied, with no system involved.
    Held(Option<String>),
}

impl Clipboard {
    /// The right one for how the app was started.
    pub fn for_run(headless: bool) -> Self {
        if headless {
            Self::Held(None)
        } else {
            Self::System
        }
    }

    pub fn copy(&mut self, text: &str) -> Result<(), String> {
        match self {
            Self::System => to_system(text),
            Self::Held(held) => {
                *held = Some(text.to_owned());
                Ok(())
            }
        }
    }
}

/// The browser answers with a promise. A refusal shows only in the console, and the panel's text is
/// still there to select by hand.
#[cfg(target_arch = "wasm32")]
fn to_system(text: &str) -> Result<(), String> {
    let window = web_sys::window().ok_or_else(|| "no window".to_owned())?;
    let _promise = window.navigator().clipboard().write_text(text);
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn to_system(text: &str) -> Result<(), String> {
    let mut last = "no clipboard tool".to_owned();
    for tool in tools() {
        match pipe_to(tool, text) {
            Ok(()) => return Ok(()),
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// The commands that set the clipboard here, the likeliest first. `clip` takes the console's code
/// page, so a character outside it can come out wrong on Windows.
#[cfg(not(target_arch = "wasm32"))]
fn tools() -> &'static [&'static [&'static str]] {
    if cfg!(windows) {
        &[&["clip"]]
    } else if cfg!(target_os = "macos") {
        &[&["pbcopy"]]
    } else {
        // The last is a Linux build under WSL with neither of the others installed.
        &[
            &["wl-copy"],
            &["xclip", "-selection", "clipboard"],
            &["xsel", "--clipboard", "--input"],
            &["clip.exe"],
        ]
    }
}

/// Output goes nowhere rather than to a pipe, as `wl-copy` and `xclip` leave a child behind that holds
/// it open, and reading it would wait for as long as the clipboard's contents last.
#[cfg(not(target_arch = "wasm32"))]
fn pipe_to(tool: &[&str], text: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let (name, args) = tool.split_first().ok_or_else(|| "no command".to_owned())?;
    let mut command = Command::new(name);
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// `CREATE_NO_WINDOW`: no console flashes up over the game.
        const NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("{name}: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|error| format!("{name}: {error}"))?;
    }
    let status = child.wait().map_err(|error| format!("{name}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{name}: {status}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-110] A headless run keeps its hands off the real clipboard.
    #[test]
    fn a_headless_run_holds_the_text() {
        let mut clipboard = Clipboard::for_run(true);
        assert_eq!(clipboard.copy("report"), Ok(()));
        assert_eq!(clipboard, Clipboard::Held(Some("report".to_owned())));
        assert_eq!(Clipboard::for_run(false), Clipboard::System);
    }

    // A tool that is not there or that fails is an error to show, not a panic.
    #[cfg(unix)]
    #[test]
    fn a_tool_that_fails_says_so() {
        let missing = pipe_to(&["no-such-clipboard-tool"], "x").expect_err("not installed");
        assert!(missing.contains("no-such-clipboard-tool"), "{missing}");
        let failed = pipe_to(&["false"], "x").expect_err("exits non-zero");
        assert!(failed.contains("false"), "{failed}");
        assert_eq!(pipe_to(&["cat"], "x"), Ok(()));
    }
}
