//! What the process was started with: flags and environment natively, the query string in a page
//! (spec 10 §3.11, `[PRES-014]`). Pure parsing, so a test needs neither a process nor a browser.

use std::path::PathBuf;

use bevy::prelude::Resource;
use thiserror::Error;

/// Which renderer draws (`[PRES-014]`). Lower case in the preference record (`crate::saves::prefs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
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
    #[error("--check and --shot-every take whole seconds, not {0}")]
    BadCheck(String),
    #[error("--ticks-per-frame takes a count above 0, not {0}")]
    BadTicksPerFrame(String),
    #[error("--extra-models takes a count from 0 to {max}, not {0}", max = MAX_EXTRA_MODELS)]
    BadExtraModels(String),
    #[error("--window takes WIDTHxHEIGHT, as 2560x1440, not {0}")]
    BadWindow(String),
    #[error("--headless has no window, so it runs on the stub, not on wenilla")]
    HeadlessWenilla,
    #[error(
        "dataRoot {0}: the engine reads the client only from /data on the page's own origin, so \
         serve the page at the root with its files in data/"
    )]
    DataRoot(String),
}

/// The most stand-ins `--extra-models` adds to a fight.
pub const MAX_EXTRA_MODELS: u8 = 16;

/// A count of stand-ins, within [`MAX_EXTRA_MODELS`].
fn extra_models(value: String) -> Result<u8, ConfigError> {
    match value.parse::<u8>() {
        Ok(count) if count <= MAX_EXTRA_MODELS => Ok(count),
        _ => Err(ConfigError::BadExtraModels(value)),
    }
}

/// `WIDTHxHEIGHT`, each above 0.
fn window_size(value: String) -> Result<(u32, u32), ConfigError> {
    let size = value
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)));
    match size {
        Some((width, height)) if width > 0 && height > 0 => Ok((width, height)),
        _ => Err(ConfigError::BadWindow(value)),
    }
}

/// A page's content pack when none is named: `content/` beside the page.
const PAGE_CONTENT: &str = "content";

/// The one data root a page can have. The fork asks `{origin}/data` for every client file whatever
/// it is told (`benilla_formats::web::data_base`), so another root would be a setting that does
/// nothing; it is refused rather than ignored. Moving it is a pin change, which no v1 page needs.
const PAGE_DATA: &[&str] = &["data", "./data", "/data", "data/", "./data/", "/data/"];

/// `%XX` and `+` decoded, as `URLSearchParams` writes them. A malformed escape stays as it is.
fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |offset: usize| {
            bytes
                .get(at + offset)
                .and_then(|byte| char::from(*byte).to_digit(16))
        };
        match bytes[at] {
            b'+' => {
                out.push(b' ');
                at += 1;
            }
            b'%' if let (Some(high), Some(low)) = (hex(1), hex(2)) => {
                #[expect(clippy::cast_possible_truncation, reason = "two hex digits")]
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            byte => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The flags, for an error message.
pub const USAGE: &str = "usage: idle-app [--content DIR] [--data DIR] [--renderer stub|wenilla] \
                         [--saves DIR] [--seed N] [--script NAME|FILE] [--ticker FILE] [--check SECS] \
                         [--shot DIR --shot-every SECS] [--ticks-per-frame N] [--headless]";

/// How this process was asked to run.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct AppConfig {
    /// The content pack, from `--content` or `IDLE_CONTENT`.
    pub content: Option<PathBuf>,
    /// The client's `Data` folder, from `--data` or `IDLE_DATA`; the wenilla renderer's alone.
    pub data: Option<PathBuf>,
    /// `--saves DIR`: the save slots' folder, in place of the platform's data folder, or of memory for
    /// a headless run (`crate::saves`).
    pub saves: Option<PathBuf>,
    /// `None` takes the preference record's, else `[PRES-014]`'s default.
    pub renderer: Option<RendererChoice>,
    /// The renderer Settings last picked, from the preference record (`crate::saves::prefs`, task
    /// 5.4.2), never from a flag. Used when `renderer` is `None`, and softer than it: one this build or
    /// this machine cannot start falls back to the stub, as the default does, with no refusal.
    pub preferred: Option<RendererChoice>,
    /// The new save's seed. `None` takes one from the clock, a script's own before that.
    pub seed: Option<u64>,
    /// A script to drive the app (`crate::script`).
    pub script: Option<String>,
    /// Writes the ticker here as well (spec 12 §3.9).
    pub ticker: Option<PathBuf>,
    /// No window and no GPU backend (`[PRES-110]`).
    pub headless: bool,
    /// `--check SECS`: the fault gate (`crate::check`).
    pub check: Option<u32>,
    /// `--shot DIR`: where `crate::shots` saves the window.
    pub shot: Option<PathBuf>,
    /// `--shot-every SECS`: how often, 30 by default.
    pub shot_every: Option<u32>,
    /// `--extra-models N`: stand-ins behind the enemy line in every fight, so spec 10 §3.12's 11
    /// models can be measured although no v1 pack has more than 3 creatures (task 4.4.3). They only
    /// stand; nothing reads them but the renderer.
    pub extra_models: u8,
    /// `--window WxH`: the native window's size in logical pixels, as spec 10 §3.12's 1440p asks
    /// (task 4.4.3). A page's canvas fits the page instead.
    pub window: Option<(u32, u32)>,
    /// `--ticks-per-frame N`: the script's sim stepped this many ticks a frame, over the script's own
    /// setting, so a script written for real time runs as fast as the stub can (`just smoke`, task
    /// 4.9.3). Native only.
    pub ticks_per_frame: Option<u32>,
    /// `--arenas DUNGEON`: no game, but a tour of that dungeon's arenas (`crate::arenas`, task 4.7.2),
    /// each saved under `--shot DIR`.
    pub arenas: Option<String>,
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
                "--content"
                    | "--data"
                    | "--saves"
                    | "--renderer"
                    | "--seed"
                    | "--script"
                    | "--ticker"
                    | "--check"
                    | "--shot"
                    | "--shot-every"
                    | "--extra-models"
                    | "--window"
                    | "--ticks-per-frame"
                    | "--arenas"
            ) {
                return Err(ConfigError::UnknownFlag(flag));
            }
            let Some(value) = args.next() else {
                return Err(ConfigError::MissingValue(flag));
            };
            match flag.as_str() {
                "--content" => config.content = Some(value.into()),
                "--data" => config.data = Some(value.into()),
                "--saves" => config.saves = Some(value.into()),
                "--ticker" => config.ticker = Some(value.into()),
                "--renderer" => config.renderer = Some(RendererChoice::parse(&value)?),
                "--seed" => {
                    let seed = value.parse().map_err(|_| ConfigError::BadSeed(value))?;
                    config.seed = Some(seed);
                }
                "--check" => {
                    let secs = value.parse().map_err(|_| ConfigError::BadCheck(value))?;
                    config.check = Some(secs);
                }
                "--shot" => config.shot = Some(value.into()),
                "--shot-every" => {
                    let secs = value.parse().map_err(|_| ConfigError::BadCheck(value))?;
                    config.shot_every = Some(secs);
                }
                "--extra-models" => config.extra_models = extra_models(value)?,
                "--window" => config.window = Some(window_size(value)?),
                "--ticks-per-frame" => match value.parse::<u32>() {
                    Ok(ticks) if ticks > 0 => config.ticks_per_frame = Some(ticks),
                    _ => return Err(ConfigError::BadTicksPerFrame(value)),
                },
                "--arenas" => config.arenas = Some(value),
                _ => config.script = Some(value),
            }
        }
        if config.headless && config.renderer == Some(RendererChoice::Wenilla) {
            return Err(ConfigError::HeadlessWenilla);
        }
        Ok(config)
    }

    /// From a page's settings as one query string (spec 10 §3.11, `[PRES-014]`). `web/boot.js` reads
    /// `config.json` (`dataRoot`, `renderer`, `contentRoot`) into `data`, `renderer` and `content`,
    /// and lays the page's own query string over it. The keys: `stub=1` (over any `renderer`),
    /// `renderer=stub|wenilla`, `content=URL`, `data=URL`, `seed=N`, `script=NAME`, `check=SECS`,
    /// `extra-models=N`.
    /// Any other key is the page's, and left alone. The content pack is at `content` beside the page
    /// unless one is named.
    pub fn from_query(query: &str) -> Result<Self, ConfigError> {
        let mut config = Self {
            content: Some(PathBuf::from(PAGE_CONTENT)),
            ..Self::default()
        };
        let mut stub = false;
        let pairs = query.trim_start_matches('?').split('&');
        for pair in pairs.filter(|pair| !pair.is_empty()) {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let value = decode(value);
            match key {
                "stub" => stub = value == "1",
                "renderer" => config.renderer = Some(RendererChoice::parse(&value)?),
                "content" => config.content = Some(value.into()),
                "data" => {
                    if !PAGE_DATA.contains(&value.as_str()) {
                        return Err(ConfigError::DataRoot(value));
                    }
                    config.data = Some(value.into());
                }
                "seed" => {
                    let seed = value.parse().map_err(|_| ConfigError::BadSeed(value))?;
                    config.seed = Some(seed);
                }
                "script" => config.script = Some(value),
                "check" => {
                    let secs = value.parse().map_err(|_| ConfigError::BadCheck(value))?;
                    config.check = Some(secs);
                }
                "extra-models" => config.extra_models = extra_models(value)?,
                _ => {}
            }
        }
        if stub {
            config.renderer = Some(RendererChoice::Stub);
        }
        Ok(config)
    }

    /// What this process was started with.
    pub fn from_platform() -> Result<Self, ConfigError> {
        #[cfg(target_arch = "wasm32")]
        {
            Self::from_query(&crate::page::config_query())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            Self::from_args(std::env::args().skip(1), |name| std::env::var(name).ok())
        }
    }

    /// The renderer to start, and why it is not the one asked for when it cannot be
    /// (`[PRES-014]`, `[ARCH-031]`). Natively the GPU is probed before wenilla is started, since Bevy
    /// panics on finding none; in a page the boot page has already asked (task 4.4.2).
    pub fn pick_renderer(&self) -> (RendererChoice, Option<String>) {
        #[cfg(all(feature = "renderer-wenilla", not(target_arch = "wasm32")))]
        let probe = idle_render_wenilla::gpu_probe;
        #[cfg(not(all(feature = "renderer-wenilla", not(target_arch = "wasm32"))))]
        let probe = || Ok("not probed".to_owned());
        self.pick_renderer_with(cfg!(feature = "renderer-wenilla"), probe)
    }

    /// [`Self::pick_renderer`] with what was built and the probe given, so a test can try each case.
    /// The probe runs only when wenilla would be picked. A failed probe for the default is a fall back
    /// to the stub, logged; for a renderer asked for, it is a refusal, which ends in `FatalError`.
    pub fn pick_renderer_with(
        &self,
        wenilla_built: bool,
        probe: impl FnOnce() -> Result<String, String>,
    ) -> (RendererChoice, Option<String>) {
        let asked = match self.renderer {
            Some(RendererChoice::Wenilla) if !wenilla_built => {
                return (
                    RendererChoice::Stub,
                    Some(
                        "this build has no wenilla renderer (feature renderer-wenilla)".to_owned(),
                    ),
                );
            }
            Some(RendererChoice::Stub) => return (RendererChoice::Stub, None),
            Some(RendererChoice::Wenilla) => true,
            None if self.preferred == Some(RendererChoice::Stub) => {
                return (RendererChoice::Stub, None);
            }
            None if wenilla_built && !self.headless => false,
            None => return (RendererChoice::Stub, None),
        };
        match probe() {
            Ok(adapter) => {
                bevy::log::info!("GPU probe: {adapter}");
                (RendererChoice::Wenilla, None)
            }
            Err(why) if asked => (
                RendererChoice::Stub,
                Some(format!("wenilla was asked for, but {why}")),
            ),
            Err(why) => {
                bevy::log::warn!("GPU probe: {why}; drawing on the stub");
                (RendererChoice::Stub, None)
            }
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

    // [PRES-043] Task 4.7.2's tour of a dungeon's arenas names the dungeon's folder.
    #[test]
    fn arenas_names_a_dungeon() {
        let config =
            AppConfig::from_args(args(&["--arenas", "deadmines"]), |_: &str| None).expect("parses");
        assert_eq!(config.arenas.as_deref(), Some("deadmines"));
        assert_eq!(
            AppConfig::from_args(args(&[]), |_: &str| None)
                .expect("parses")
                .arenas,
            None
        );
    }

    // [PRES-110] Task 4.9.3: a script for real time, fast-forwarded for `just smoke`.
    #[test]
    fn ticks_per_frame_is_a_count_above_zero() {
        let none = |_: &str| None;
        let config =
            AppConfig::from_args(args(&["--ticks-per-frame", "50"]), none).expect("parses");
        assert_eq!(config.ticks_per_frame, Some(50));
        for bad in ["0", "-1", "fast"] {
            assert_eq!(
                AppConfig::from_args(args(&["--ticks-per-frame", bad]), none),
                Err(ConfigError::BadTicksPerFrame(bad.to_owned()))
            );
        }
    }

    // [PRES-100] Task 4.4.3's stand-ins, from either platform, with a count out of range refused.
    #[test]
    fn extra_models_are_counted_and_bounded() {
        let none = |_: &str| None;
        let config = AppConfig::from_args(args(&["--extra-models", "3"]), none).expect("parses");
        assert_eq!(config.extra_models, 3);
        let plain = AppConfig::from_args(args(&[]), none).expect("parses");
        assert_eq!(plain.extra_models, 0);
        assert_eq!(
            AppConfig::from_args(args(&["--extra-models", "17"]), none),
            Err(ConfigError::BadExtraModels("17".to_owned()))
        );
        let sized = AppConfig::from_args(args(&["--window", "2560x1440"]), none).expect("parses");
        assert_eq!(sized.window, Some((2560, 1440)));
        for bad in ["2560", "0x1440", "wide"] {
            assert_eq!(
                AppConfig::from_args(args(&["--window", bad]), none),
                Err(ConfigError::BadWindow(bad.to_owned()))
            );
        }
        let page = AppConfig::from_query("?script=perf&extra-models=3").expect("parses");
        assert_eq!(page.extra_models, 3);
        assert_eq!(
            AppConfig::from_query("extra-models=-1"),
            Err(ConfigError::BadExtraModels("-1".to_owned()))
        );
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

    fn query(text: &str) -> AppConfig {
        AppConfig::from_query(text).expect("parses")
    }

    // [PRES-014] `?stub=1` picks the stub, over a `renderer` from `config.json`.
    #[test]
    fn the_query_string_picks_the_stub() {
        let stub = Some(RendererChoice::Stub);
        assert_eq!(query("?stub=1").renderer, stub);
        assert_eq!(query("?a=2&stub=1").renderer, stub);
        assert_eq!(query("renderer=wenilla&stub=1").renderer, stub);
        assert_eq!(query("?stub=0").renderer, None);
        assert_eq!(query("").renderer, None);
        assert_eq!(
            query("renderer=wenilla").renderer,
            Some(RendererChoice::Wenilla)
        );
    }

    // Spec 10 §3.11, [PRES-090] What `web/boot.js` hands over: config.json's roots, encoded as
    // `URLSearchParams` writes them, and a script, seed and check from the page's query string.
    #[test]
    fn a_page_reads_its_settings_from_one_query_string() {
        let config = query("content=packs%2Fbase&data=data&script=check&seed=7&check=900&walk=1");
        assert_eq!(config.content, Some(PathBuf::from("packs/base")));
        assert_eq!(config.data, Some(PathBuf::from("data")));
        assert_eq!(config.script.as_deref(), Some("check"));
        assert_eq!(config.seed, Some(7));
        assert_eq!(config.check, Some(900));
        assert_eq!(query("").content, Some(PathBuf::from("content")));
        assert_eq!(decode("a+b%20c%2"), "a b c%2");
        assert_eq!(
            AppConfig::from_query("seed=x"),
            Err(ConfigError::BadSeed("x".to_owned()))
        );
        assert_eq!(
            AppConfig::from_query("renderer=webgl"),
            Err(ConfigError::BadRenderer("webgl".to_owned()))
        );
    }

    // [PRES-012] The engine reads only `/data`, so another root is refused, not quietly ignored.
    #[test]
    fn a_data_root_the_engine_cannot_use_is_refused() {
        assert_eq!(query("data=%2Fdata%2F").data, Some(PathBuf::from("/data/")));
        assert_eq!(
            AppConfig::from_query("data=https%3A%2F%2Fcdn.example%2Fwow"),
            Err(ConfigError::DataRoot("https://cdn.example/wow".to_owned()))
        );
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

    // [PRES-014] The default is wenilla only when it is built and the GPU probe passes; a renderer
    // asked for and not startable is a refusal; the probe runs only when wenilla would start.
    #[test]
    fn the_gpu_probe_decides_the_default() {
        let found = || Ok("RTX (Vulkan, DiscreteGpu)".to_owned());
        let none = || Err("no GPU adapter".to_owned());
        let never = || -> Result<String, String> { panic!("probed for nothing") };
        let default = AppConfig::default();
        let wenilla = AppConfig {
            renderer: Some(RendererChoice::Wenilla),
            ..AppConfig::default()
        };
        let stub = AppConfig {
            renderer: Some(RendererChoice::Stub),
            ..AppConfig::default()
        };
        assert_eq!(
            default.pick_renderer_with(true, found),
            (RendererChoice::Wenilla, None)
        );
        assert_eq!(
            default.pick_renderer_with(true, none),
            (RendererChoice::Stub, None)
        );
        assert_eq!(
            default.pick_renderer_with(false, never),
            (RendererChoice::Stub, None)
        );
        assert_eq!(
            wenilla.pick_renderer_with(true, found),
            (RendererChoice::Wenilla, None)
        );
        let (choice, refused) = wenilla.pick_renderer_with(true, none);
        assert_eq!(choice, RendererChoice::Stub);
        assert!(refused.is_some_and(|why| why.contains("no GPU adapter")));
        let (choice, refused) = wenilla.pick_renderer_with(false, never);
        assert_eq!(choice, RendererChoice::Stub);
        assert!(refused.is_some());
        assert_eq!(
            stub.pick_renderer_with(true, never),
            (RendererChoice::Stub, None)
        );
        let headless = AppConfig {
            headless: true,
            ..AppConfig::default()
        };
        assert_eq!(
            headless.pick_renderer_with(true, never),
            (RendererChoice::Stub, None)
        );
    }

    // [PRES-014] Task 5.4.2: the renderer the preference record names is taken when the command line
    // names none, and is softer than a flag: wenilla preferred and not startable is the stub, with no
    // refusal; a flag wins over it.
    #[test]
    fn the_preferred_renderer_is_taken_when_none_is_asked_for() {
        let found = || Ok("RTX (Vulkan, DiscreteGpu)".to_owned());
        let none = || Err("no GPU adapter".to_owned());
        let never = || -> Result<String, String> { panic!("probed for nothing") };
        let prefers = |choice| AppConfig {
            preferred: Some(choice),
            ..AppConfig::default()
        };
        assert_eq!(
            prefers(RendererChoice::Stub).pick_renderer_with(true, never),
            (RendererChoice::Stub, None)
        );
        assert_eq!(
            prefers(RendererChoice::Wenilla).pick_renderer_with(true, found),
            (RendererChoice::Wenilla, None)
        );
        assert_eq!(
            prefers(RendererChoice::Wenilla).pick_renderer_with(true, none),
            (RendererChoice::Stub, None)
        );
        assert_eq!(
            prefers(RendererChoice::Wenilla).pick_renderer_with(false, never),
            (RendererChoice::Stub, None)
        );
        let flag = AppConfig {
            renderer: Some(RendererChoice::Wenilla),
            ..prefers(RendererChoice::Stub)
        };
        assert_eq!(
            flag.pick_renderer_with(true, found),
            (RendererChoice::Wenilla, None)
        );
    }

    // [PRES-014] `--check` takes whole seconds.
    #[test]
    fn the_check_flag_takes_seconds() {
        let config = AppConfig::from_args(args(&["--check", "90"]), |_| None).expect("parses");
        assert_eq!(config.check, Some(90));
        let shots = AppConfig::from_args(args(&["--shot", "out", "--shot-every", "20"]), |_| None);
        let shots = shots.expect("parses");
        assert_eq!(shots.shot, Some(PathBuf::from("out")));
        assert_eq!(shots.shot_every, Some(20));
        assert_eq!(
            AppConfig::from_args(args(&["--check", "1.5"]), |_| None),
            Err(ConfigError::BadCheck("1.5".to_owned()))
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
