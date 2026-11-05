//! What the process was started with: flags and environment natively, the query string in a page
//! (spec 10 §3.11, `[PRES-014]`). Pure parsing, so a test needs neither a process nor a browser.

use std::path::PathBuf;

use bevy::prelude::Resource;
use thiserror::Error;

/// Which renderer draws (`[PRES-014]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RendererChoice {
    Stub,
    Wenilla,
}

impl RendererChoice {
    pub fn parse(value: &str) -> Result<Self, ConfigError> {
        match value {
            "stub" => Ok(Self::Stub),
            "wenilla" => Ok(Self::Wenilla),
            other => Err(ConfigError::BadRenderer(other.to_owned())),
        }
    }
}

/// A command line the app cannot start from.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("unknown flag {0}")]
    UnknownFlag(String),
    #[error("{0} needs a value")]
    MissingValue(String),
    #[error("--renderer takes stub or wenilla, not {0}")]
    BadRenderer(String),
    #[error("--seed takes an unsigned integer, not {0}")]
    BadSeed(String),
    #[error("--headless has no window, so it runs on the stub, not on wenilla")]
    HeadlessWenilla,
}

/// The flags, for an error message.
pub const USAGE: &str = "usage: idle-app [--content DIR] [--data DIR] [--renderer stub|wenilla] \
                         [--seed N] [--script smoke|fatal|FILE] [--ticker FILE] [--headless]";

/// How this process was asked to run.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct AppConfig {
    /// The content pack, from `--content` or `IDLE_CONTENT`.
    pub content: Option<PathBuf>,
    /// The client's `Data` folder, from `--data` or `IDLE_DATA`; the wenilla renderer's alone.
    pub data: Option<PathBuf>,
    /// `None` takes `[PRES-014]`'s default.
    pub renderer: Option<RendererChoice>,
    /// The new save's seed. `None` takes one from the clock, a script's own before that.
    pub seed: Option<u64>,
    /// A script to drive the app (`crate::script`).
    pub script: Option<String>,
    /// Writes the ticker here as well (spec 12 §3.9).
    pub ticker: Option<PathBuf>,
    /// No window and no GPU backend (`[PRES-110]`).
    pub headless: bool,
}

impl AppConfig {
    /// From a native command line, flags over environment (`[PRES-014]`, spec 10 §3.11).
    pub fn from_args(
        args: impl IntoIterator<Item = String>,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, ConfigError> {
        let mut config = Self {
            content: env("IDLE_CONTENT").map(PathBuf::from),
            data: env("IDLE_DATA").map(PathBuf::from),
            renderer: env("IDLE_RENDERER")
                .map(|value| RendererChoice::parse(&value))
                .transpose()?,
            ..Self::default()
        };
        let mut args = args.into_iter();
        while let Some(flag) = args.next() {
            if flag == "--headless" {
                config.headless = true;
                continue;
            }
            if !matches!(
                flag.as_str(),
                "--content" | "--data" | "--renderer" | "--seed" | "--script" | "--ticker"
            ) {
                return Err(ConfigError::UnknownFlag(flag));
            }
            let Some(value) = args.next() else {
                return Err(ConfigError::MissingValue(flag));
            };
            match flag.as_str() {
                "--content" => config.content = Some(value.into()),
                "--data" => config.data = Some(value.into()),
                "--ticker" => config.ticker = Some(value.into()),
                "--renderer" => config.renderer = Some(RendererChoice::parse(&value)?),
                "--seed" => {
                    let seed = value.parse().map_err(|_| ConfigError::BadSeed(value))?;
                    config.seed = Some(seed);
                }
                _ => config.script = Some(value),
            }
        }
        if config.headless && config.renderer == Some(RendererChoice::Wenilla) {
            return Err(ConfigError::HeadlessWenilla);
        }
        Ok(config)
    }

    /// From a page's query string, `?stub=1` the one setting so far (`[PRES-014]`). Task 4.4.2 adds
    /// `config.json` under it (spec 10 §3.11).
    pub fn from_query(query: &str) -> Self {
        let stub = query
            .trim_start_matches('?')
            .split('&')
            .any(|pair| pair == "stub=1");
        Self {
            renderer: stub.then_some(RendererChoice::Stub),
            ..Self::default()
        }
    }

    /// What this process was started with.
    pub fn from_platform() -> Result<Self, ConfigError> {
        #[cfg(target_arch = "wasm32")]
        {
            let query = web_sys::window()
                .and_then(|window| window.location().search().ok())
                .unwrap_or_default();
            Ok(Self::from_query(&query))
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            Self::from_args(std::env::args().skip(1), |name| std::env::var(name).ok())
        }
    }

    /// The renderer to start, and why it is not the one asked for when it cannot be
    /// (`[PRES-014]`, `[ARCH-031]`). The GPU probe joins the default in task 4.4.1.
    pub fn pick_renderer(&self) -> (RendererChoice, Option<String>) {
        let wenilla_built = cfg!(feature = "renderer-wenilla");
        match self.renderer {
            Some(RendererChoice::Wenilla) if !wenilla_built => (
                RendererChoice::Stub,
                Some("this build has no wenilla renderer (feature renderer-wenilla)".to_owned()),
            ),
            Some(choice) => (choice, None),
            None if wenilla_built && !self.headless => (RendererChoice::Wenilla, None),
            None => (RendererChoice::Stub, None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    // [PRES-014] A flag beats its environment variable.
    // Spec 12 §3.9: where a script's ticker goes.
    #[test]
    fn the_ticker_flag_takes_a_path() {
        let args = ["--ticker", "out/ticker.txt"].map(str::to_owned);
        let config = AppConfig::from_args(args, |_| None).expect("the flag");
        assert_eq!(config.ticker, Some(PathBuf::from("out/ticker.txt")));
        let bare = ["--ticker".to_owned()];
        assert_eq!(
            AppConfig::from_args(bare, |_| None),
            Err(ConfigError::MissingValue("--ticker".to_owned()))
        );
    }

    #[test]
    fn flags_override_the_environment() {
        let env = |name: &str| match name {
            "IDLE_CONTENT" => Some("from-env".to_owned()),
            "IDLE_RENDERER" => Some("wenilla".to_owned()),
            "IDLE_DATA" => Some("data-env".to_owned()),
            _ => None,
        };
        let config = AppConfig::from_args(args(&["--renderer", "stub", "--content", "x"]), env);
        let config = config.expect("parses");
        assert_eq!(config.renderer, Some(RendererChoice::Stub));
        assert_eq!(config.content, Some(PathBuf::from("x")));
        assert_eq!(config.data, Some(PathBuf::from("data-env")));
    }

    // [PRES-014]
    #[test]
    fn a_bad_command_line_says_what_is_wrong() {
        let none = |_: &str| None;
        assert_eq!(
            AppConfig::from_args(args(&["--renderer", "vulkan"]), none),
            Err(ConfigError::BadRenderer("vulkan".to_owned()))
        );
        assert_eq!(
            AppConfig::from_args(args(&["--seed"]), none),
            Err(ConfigError::MissingValue("--seed".to_owned()))
        );
        assert_eq!(
            AppConfig::from_args(args(&["--wat"]), none),
            Err(ConfigError::UnknownFlag("--wat".to_owned()))
        );
        assert_eq!(
            AppConfig::from_args(args(&["--headless", "--renderer", "wenilla"]), none),
            Err(ConfigError::HeadlessWenilla)
        );
    }

    // [PRES-014] `?stub=1` picks the stub; nothing else in the query does.
    #[test]
    fn the_query_string_picks_the_stub() {
        let stub = Some(RendererChoice::Stub);
        assert_eq!(AppConfig::from_query("?stub=1").renderer, stub);
        assert_eq!(AppConfig::from_query("?a=2&stub=1").renderer, stub);
        assert_eq!(AppConfig::from_query("?stub=0").renderer, None);
        assert_eq!(AppConfig::from_query("").renderer, None);
    }

    // [PRES-014] [ARCH-031] With no wenilla built, the stub draws and says why.
    #[cfg(not(feature = "renderer-wenilla"))]
    #[test]
    fn asking_for_a_renderer_not_built_falls_back_and_says_so() {
        let asked = AppConfig {
            renderer: Some(RendererChoice::Wenilla),
            ..AppConfig::default()
        };
        let (choice, reason) = asked.pick_renderer();
        assert_eq!(choice, RendererChoice::Stub);
        assert!(reason.is_some());
        assert_eq!(
            AppConfig::default().pick_renderer(),
            (RendererChoice::Stub, None)
        );
    }

    // [PRES-014] [PRES-110] A headless run never defaults to the engine.
    #[test]
    fn headless_defaults_to_the_stub() {
        let config = AppConfig {
            headless: true,
            ..AppConfig::default()
        };
        assert_eq!(config.pick_renderer(), (RendererChoice::Stub, None));
    }
}
