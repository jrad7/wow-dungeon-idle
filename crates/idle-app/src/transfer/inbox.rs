//! Where a page's late answers land: the clipboard's text, or a picked file's (spec 11 §3.4 step 1). A
//! promise resolves outside any Bevy system, so it leaves its text here and `super::poll_inbox` reads
//! it next frame. Native reads answer at once and never come here.

use std::sync::Mutex;

static INBOX: Mutex<Vec<Result<String, String>>> = Mutex::new(Vec::new());

/// Text that arrived, or why none did.
pub fn deliver(text: Result<String, String>) {
    if let Ok(mut inbox) = INBOX.lock() {
        inbox.push(text);
    }
}

/// Everything that arrived since the last call, oldest first.
pub fn drain() -> Vec<Result<String, String>> {
    INBOX
        .lock()
        .map(|mut inbox| std::mem::take(&mut *inbox))
        .unwrap_or_default()
}
