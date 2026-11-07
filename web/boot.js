// Boots the browser build (spec 10 §3.11, [PRES-090]): plain static files, relative paths, no game
// UI (ADR-0002). Each step also goes to the console as a `boot:` line, so a headless run can read it.
//
// The page's settings are `config.json` beside it, if there is one, with the query string laid over
// it. They reach the game as one query string in `globalThis.idleConfig`, which `idle_app::config`
// parses. The game tells the page when its first screen is up (`idle:scene-up`) and when it cannot
// start at all (`idle:fatal`), as DOM events on `window` (`idle_app::page`).

// wasm-bindgen's `--out-name game`, for the app and the spike alike.
const GLUE = "./game.js";
const WASM = "./game_bg.wasm";
const CONFIG = "./config.json";
const CANVAS_ID = "idle";
// How many of the game's last console lines a panic's overlay shows, as its diagnostics.
const DIAGNOSTIC_LINES = 12;
const MEBIBYTE = 1024 * 1024;
// What the engine reads before any scene, as a JSON array of client names (`just asset-derive`'s
// preload.txt, written beside the export's `__index`). Its files are read one at a time on the page's
// thread, so a first run fetches them here first, many at once, under the bar.
const PRELOAD = "./data/__preload";
const PRELOAD_AT_ONCE = 8;
// The list last preloaded, its whole text (a few KB), so a new export preloads again.
const PRELOADED_KEY = "idle:preloaded";
// config.json's fields, and the query keys they become.
const CONFIG_KEYS = { dataRoot: "data", renderer: "renderer", contentRoot: "content" };
// The spike says when its scene is up only by a console line: its first phase past Loading. It goes
// with the spike, in task 4.9.1.
const SPIKE_SCENE_IS_UP = /^spike: (?!Loading )\w+ at /;

const loader = document.getElementById("loader");
const bar = document.getElementById("bar");
const statusLine = document.getElementById("status");
const notice = document.getElementById("notice");

const log = console.log.bind(console);
const logError = console.error.bind(console);
const recentLines = [];
let fatalShown = false;

function setStatus(text) {
  statusLine.textContent = text;
  log(`boot: ${text}`);
}

/// A page that cannot go on: no WebGPU, or the game died. The text stays selectable, to report it.
function showNotice(title, body) {
  loader.hidden = true;
  notice.hidden = false;
  notice.querySelector("h1").textContent = title;
  notice.querySelector("pre").textContent = body;
  log(`boot: notice: ${title}`);
}

function showFatal(detail) {
  if (fatalShown) {
    return;
  }
  fatalShown = true;
  const diagnostics = recentLines.length ? `\n\nLast lines:\n${recentLines.join("\n")}` : "";
  showNotice("The game stopped", `${detail}${diagnostics}\n\nReload the page to start again.`);
}

function text(args) {
  return args.map(String).join(" ");
}

/// console_error_panic_hook (which Bevy installs) reports a panic through console.error, then the
/// wasm traps. Bevy's error log uses console.error too, and those are not fatal, so only the hook's
/// wording counts.
function sceneUp() {
  if (!loader.hidden) {
    log(`boot: scene up at ${Math.round(performance.now())} ms`);
    loader.hidden = true;
  }
}

function watchConsole() {
  console.log = (...args) => {
    log(...args);
    const line = text(args);
    if (!line.startsWith("boot:")) {
      recentLines.push(line);
      recentLines.splice(0, recentLines.length - DIAGNOSTIC_LINES);
    }
    if (SPIKE_SCENE_IS_UP.test(line)) {
      sceneUp();
    }
  };
  console.error = (...args) => {
    logError(...args);
    const line = text(args);
    if (line.includes("panicked at")) {
      showFatal(line);
    }
  };
}

/// Browsers report this one through window.onerror though nothing went wrong.
function isHarmless(message) {
  return String(message).includes("ResizeObserver loop");
}

function watchGame() {
  window.addEventListener("idle:scene-up", sceneUp);
  window.addEventListener("idle:fatal", (event) => showFatal(String(event.detail)));
}

/// config.json, if the page has one, then the query string over it, as one query string. A config
/// that is there but is not JSON is a fault to show, not one to guess past.
async function readConfig() {
  const settings = new URLSearchParams();
  const response = await fetch(CONFIG, { cache: "no-cache" });
  if (response.ok) {
    let config;
    try {
      config = await response.json();
    } catch (error) {
      throw new Error(`${CONFIG}: ${error}`);
    }
    for (const [field, key] of Object.entries(CONFIG_KEYS)) {
      const value = config[field];
      if (value !== undefined && value !== null && value !== "") {
        settings.set(key, String(value));
      }
    }
  } else if (response.status !== 404) {
    throw new Error(`${CONFIG}: HTTP ${response.status}`);
  }
  for (const [key, value] of new URLSearchParams(location.search)) {
    settings.set(key, value);
  }
  return settings.toString();
}

function watchErrors() {
  window.addEventListener("error", (event) => {
    if (!isHarmless(event.message)) {
      showFatal(String(event.error ?? event.message));
    }
  });
  window.addEventListener("unhandledrejection", (event) => {
    showFatal(String(event.reason));
  });
}

/// Why this browser cannot run the game, or null if it can. The wasm is not fetched otherwise.
async function webGpuProblem() {
  if (!window.isSecureContext) {
    return (
      "Browsers offer WebGPU only on https:// or localhost, and this page is at\n" +
      `${location.origin || location.href}.\n\nOpen it through http://localhost instead.`
    );
  }
  if (!navigator.gpu) {
    return (
      "This browser has no WebGPU.\n\n" +
      "Use a current Chrome or Edge. On Linux, Chrome also needs\n" +
      "chrome://flags/#enable-unsafe-webgpu turned on."
    );
  }
  const adapter = await navigator.gpu.requestAdapter();
  if (!adapter) {
    return (
      "This browser has WebGPU but found no graphics adapter it can use.\n\n" +
      "Check that hardware acceleration is on in the browser's settings,\n" +
      "and that the graphics driver is up to date."
    );
  }
  return null;
}

function mebibytes(bytes) {
  return (bytes / MEBIBYTE).toFixed(0);
}

/// The wasm, as a response that moves the bar as it is read. A compressed response's length is not
/// the length read here, so that case, like a missing length, shows a running count on a moving bar.
async function fetchWasm() {
  const response = await fetch(WASM);
  if (!response.ok) {
    throw new Error(`${WASM}: HTTP ${response.status}`);
  }
  const length = Number(response.headers.get("Content-Length"));
  const total = response.headers.has("Content-Encoding") ? 0 : length;
  if (total > 0) {
    bar.max = total;
  }
  let loaded = 0;
  let shown = "";
  const counted = response.body.pipeThrough(
    new TransformStream({
      transform(chunk, controller) {
        loaded += chunk.byteLength;
        if (total > 0) {
          bar.value = loaded;
        }
        const line = total > 0
          ? `Downloading ${mebibytes(loaded)} of ${mebibytes(total)} MiB`
          : `Downloading ${mebibytes(loaded)} MiB`;
        if (line !== shown) {
          shown = line;
          statusLine.textContent = line;
        }
        controller.enqueue(chunk);
      },
      flush() {
        bar.removeAttribute("value");
        setStatus("Starting");
      },
    }),
  );
  return new Response(counted, { headers: { "Content-Type": "application/wasm" } });
}

/// A client name as the export serves it: lower case, real folders, each part encoded (the fork's
/// `static-data` spelling, `benilla_formats::web::static_name`).
function dataUrl(name) {
  const parts = name.replace(/\\/g, "/").toLowerCase().split("/");
  return "./data/" + parts.map(encodeURIComponent).join("/");
}

/// Whether this browser preloaded this list before: once per list, so a warm visit does not pay again.
/// Storage that is missing or refuses reads as "not yet", and a refused write only means the next visit
/// preloads again.
function preloadedBefore(key) {
  try {
    return localStorage.getItem(PRELOADED_KEY) === key;
  } catch {
    return false;
  }
}

function rememberPreloaded(key) {
  try {
    localStorage.setItem(PRELOADED_KEY, key);
  } catch {}
}

/// The preload list's files into the browser's cache on a first visit, with the bar counting them. A
/// page with no list (the stub, or an export from before it) goes straight on, and a file that fails is
/// the engine's to report when it reads it.
async function preload(settings) {
  const query = new URLSearchParams(settings);
  if (query.get("stub") === "1" || query.get("renderer") === "stub") {
    return;
  }
  const response = await fetch(PRELOAD, { cache: "no-cache" });
  if (!response.ok) {
    log(`boot: no preload list (HTTP ${response.status})`);
    return;
  }
  const listed = await response.text();
  if (preloadedBefore(listed)) {
    log("boot: preload skipped, done on an earlier visit");
    return;
  }
  const names = JSON.parse(listed);
  const started = performance.now();
  bar.max = names.length;
  let next = 0;
  let done = 0;
  let failed = 0;
  async function worker() {
    while (next < names.length) {
      const name = names[next++];
      try {
        const file = await fetch(dataUrl(name));
        if (file.ok) {
          await file.arrayBuffer();
        } else {
          failed += 1;
        }
      } catch {
        failed += 1;
      }
      done += 1;
      bar.value = done;
      statusLine.textContent = `Preparing game files ${done} of ${names.length}`;
    }
  }
  await Promise.all(Array.from({ length: PRELOAD_AT_ONCE }, worker));
  bar.removeAttribute("value");
  log(
    `boot: preloaded ${done - failed} of ${names.length} files in ` +
      `${Math.round(performance.now() - started)} ms, ${failed} failed`,
  );
  if (failed === 0) {
    rememberPreloaded(listed);
  }
}

async function boot() {
  watchConsole();
  watchErrors();
  watchGame();

  const problem = await webGpuProblem();
  if (problem) {
    showNotice("This game needs WebGPU", problem);
    return;
  }

  globalThis.idleConfig = await readConfig();
  log(`boot: config ${globalThis.idleConfig || "(none)"}`);

  const canvas = document.createElement("canvas");
  canvas.id = CANVAS_ID;
  document.body.prepend(canvas);

  await preload(globalThis.idleConfig);

  setStatus("Downloading");
  const started = performance.now();
  const { default: init } = await import(GLUE);
  const wasm = await fetchWasm();
  await init({ module_or_path: wasm });
  log(`boot: wasm started in ${Math.round(performance.now() - started)} ms`);
}

boot().catch((error) => showFatal(String(error)));
