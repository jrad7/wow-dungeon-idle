//! Text to and from the system clipboard (spec 10 §3.10, and spec 11 §3.4's export and import), with
//! no new crate: a page has `navigator.clipboard` through `web-sys`, and native pipes to and from the
//! tool each system ships. A machine with none gets an error, which the caller shows.
//!
//! A headless run, and any run a script drives, holds the text instead, so that tests and scripts read
//! it back and never overwrite what the person running them has copied, and a page's script pastes
//! without the browser asking anyone (task 4.9.3). A page reads the clipboard by a promise, so its paste comes later,
//! through `crate::transfer`'s inbox.

use bevy::prelude::Resource;

/// Where copied text goes.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub enum Clipboard {
    System,
    /// What was last copied, with no system involved.
    Held(Option<String>),
}

impl Clipboard {
    /// The right one for how the app was started: `held` for a headless or scripted run.
    pub fn for_run(held: bool) -> Self {
        if held { Self::Held(None) } else { Self::System }
    }

    /// The clipboard's text: at once, or in a page later, by `crate::transfer::inbox`.
    pub fn paste(&self) -> Pasted {
        match self {
            Self::System => from_system(),
            Self::Held(Some(text)) => Pasted::Text(text.clone()),
            Self::Held(None) => Pasted::Failed("the clipboard is empty".to_owned()),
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

/// What [`Clipboard::paste`] got.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pasted {
    Text(String),
    Failed(String),
    /// A page's promise: the text arrives in `crate::transfer::inbox`.
    Later,
}

/// The browser asks the player, and answers with a promise; its text or refusal goes to the inbox.
#[cfg(target_arch = "wasm32")]
fn from_system() -> Pasted {
    let Some(window) = web_sys::window() else {
        return Pasted::Failed("no window".to_owned());
    };
    let promise = window.navigator().clipboard().read_text();
    wasm_bindgen_futures::spawn_local(async move {
        let read = wasm_bindgen_futures::JsFuture::from(promise).await;
        crate::transfer::inbox::deliver(match read {
            Ok(text) => text
                .as_string()
                .ok_or_else(|| "the clipboard holds no text".to_owned()),
            Err(error) => Err(format!(
                "the browser refused to read the clipboard: {error:?}"
            )),
        });
    });
    Pasted::Later
}

#[cfg(not(target_arch = "wasm32"))]
fn from_system() -> Pasted {
    let mut last = "no clipboard tool".to_owned();
    for tool in paste_tools() {
        match read_from(tool) {
            Ok(text) => return Pasted::Text(text),
            Err(error) => last = error,
        }
    }
    Pasted::Failed(last)
}

/// The commands that print the clipboard here, the likeliest first.
#[cfg(not(target_arch = "wasm32"))]
fn paste_tools() -> &'static [&'static [&'static str]] {
    if cfg!(windows) {
        &[&["powershell", "-NoProfile", "-Command", "Get-Clipboard -Raw"]]
    } else if cfg!(target_os = "macos") {
        &[&["pbpaste"]]
    } else {
        &[
            &["wl-paste", "--no-newline"],
            &["xclip", "-selection", "clipboard", "-o"],
            &["xsel", "--clipboard", "--output"],
            &[
                "powershell.exe",
                "-NoProfile",
                "-Command",
                "Get-Clipboard -Raw",
            ],
        ]
    }
}

/// What `tool` prints, as text.
#[cfg(not(target_arch = "wasm32"))]
fn read_from(tool: &[&str]) -> Result<String, String> {
    use std::process::{Command, Stdio};

    let (name, args) = tool.split_first().ok_or_else(|| "no command".to_owned())?;
    let mut command = Command::new(name);
    command
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// `CREATE_NO_WINDOW`, as for copying.
        const NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(NO_WINDOW);
    }
    let output = command
        .output()
        .map_err(|error| format!("{name}: {error}"))?;
    if !output.status.success() {
        return Err(format!("{name}: {}", output.status));
    }
    String::from_utf8(output.stdout).map_err(|_| format!("{name}: the clipboard is not text"))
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
        assert_eq!(clipboard.paste(), Pasted::Text("report".to_owned()));
        assert!(matches!(
            Clipboard::for_run(true).paste(),
            Pasted::Failed(_)
        ));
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
        assert_eq!(
            read_from(&["echo", "-n", "WDI1:x"]),
            Ok("WDI1:x".to_owned())
        );
        assert!(read_from(&["false"]).is_err());
    }
}
