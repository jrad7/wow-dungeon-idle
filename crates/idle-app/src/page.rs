//! What the app tells whoever started it: a process's stdout and stderr, or, in a page, the console
//! and `web/boot.js` (spec 10 §3.11, task 4.4.2). `println!` reaches nothing on
//! `wasm32-unknown-unknown`, so every line a run reports goes through [`say!`] and [`say_err!`].
//!
//! The page learns two things from the app by DOM event on `window`, never from a console line:
//!
//! - `idle:scene-up`, once, in the first frame past `Boot`. The loader stays up until then, since the
//!   canvas has nothing to show before it.
//! - `idle:fatal`, with the reason as `detail`, when the app cannot start at all (a config it cannot
//!   read). Anything later is the app's own `FatalError` screen.

use bevy::prelude::*;

/// A line of what the run is doing: stdout natively, `console.log` in a page.
macro_rules! say {
    ($($arg:tt)*) => {
        $crate::page::line(&format!($($arg)*))
    };
}

/// A line about something wrong: stderr natively, `console.error` in a page.
macro_rules! say_err {
    ($($arg:tt)*) => {
        $crate::page::error_line(&format!($($arg)*))
    };
}

pub(crate) use {say, say_err};

/// [`say!`]'s output.
pub fn line(text: &str) {
    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&text.into());
    #[cfg(not(target_arch = "wasm32"))]
    println!("{text}");
}

/// [`say_err!`]'s output.
pub fn error_line(text: &str) {
    #[cfg(target_arch = "wasm32")]
    web_sys::console::error_1(&text.into());
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{text}");
}

/// The event `web/boot.js` hides its loader on.
pub const SCENE_UP: &str = "idle:scene-up";

/// The event `web/boot.js` shows its notice on.
pub const FATAL: &str = "idle:fatal";

/// The global `web/boot.js` leaves the page's settings in, `config.json` with the query string laid
/// over it, as one query string (spec 10 §3.11).
pub const CONFIG_GLOBAL: &str = "idleConfig";

/// Dispatches `name` on `window`, with `detail` if given. Natively there is no page, so nothing.
pub fn tell_page(name: &str, detail: Option<&str>) {
    #[cfg(target_arch = "wasm32")]
    {
        let init = web_sys::CustomEventInit::new();
        if let Some(detail) = detail {
            init.set_detail(&detail.into());
        }
        let sent = web_sys::CustomEvent::new_with_event_init_dict(name, &init).and_then(|event| {
            web_sys::window()
                .ok_or_else(|| "no window".into())
                .and_then(|window| window.dispatch_event(&event))
        });
        if let Err(error) = sent {
            error_line(&format!("cannot tell the page {name}: {error:?}"));
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = (name, detail);
}

/// `idle:scene-up`, once. Runs in every state but `Boot`, so `FatalError`'s screen counts: it has
/// the reason on it.
pub(crate) fn signal_scene_up(mut sent: Local<bool>) {
    if !*sent {
        *sent = true;
        tell_page(SCENE_UP, None);
    }
}

/// The page's settings as a query string: what `web/boot.js` left in [`CONFIG_GLOBAL`], or the
/// page's own query string if it left nothing.
#[cfg(target_arch = "wasm32")]
pub fn config_query() -> String {
    let given = js_sys::Reflect::get(&js_sys::global(), &CONFIG_GLOBAL.into())
        .ok()
        .and_then(|value| value.as_string());
    given.unwrap_or_else(|| {
        web_sys::window()
            .and_then(|window| window.location().search().ok())
            .unwrap_or_default()
    })
}

/// Seconds since 1970 by the page's clock, `SystemTime` having none in a page.
#[cfg(target_arch = "wasm32")]
pub fn now_unix() -> u64 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "milliseconds since 1970, positive and well inside u64"
    )]
    let secs = (js_sys::Date::now() / 1000.0) as u64;
    secs
}
