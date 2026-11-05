# idle-app

The game: a Bevy app over the deterministic sim and the renderer port. It plays events and reads
snapshots, and decides nothing (`[ARCH-040]`).

- **Specs:** 01 §4.5, 10. ADRs 0002, 0006, 0007, 0047.
- **Depends on:** `idle-sim`, `idle-content`, `idle-render`, `idle-render-stub`, and
  `idle-render-wenilla` behind `renderer-wenilla`. Bevy at wenilla's version and features.
- **Must not depend on:** any `benilla-*` or `wenilla*` crate directly (`[ARCH-030]`, `just deny`).

Task 4.1.1 is the skeleton: the states of spec 10 §3.2 with a line of text as each screen, a stand-in
for the event player that moves between them, and a script to drive it. The rest of Phase 4 fills it in.

| Module | Holds |
|---|---|
| `config` | Flags, environment, and `?stub=1` (`[PRES-014]`). Pure, so tests need no process or page |
| `states` | `AppState`, `RunState`, `Stage`, `StateTrace` (`[PRES-001]`) |
| `session` | `Session`, the one door to the sim. Its `Game` is private (`[PRES-050]`) |
| `player` | Runs the clock and turns events into state changes. Task 4.2 replaces its pacing and dispatch |
| `render` | The renderer resource, the one reader of its events (`Rendered`, `AssetFailures`), and the run's interior (`[PRES-003]`). Task 4.3.1 builds the scene here |
| `diagnostics` | The `F3` panel (`[PRES-080]`): `Report` and its text, *Copy diagnostics* |
| `clipboard` | Text to the system's clipboard, with no new crate. A headless run holds it instead |
| `screens` | `Boot`, the placeholder screens, `Intent`, and the command path (`[PRES-111]`) |
| `ui` | The toolkit (`[PRES-060]`–`[PRES-062]`): `theme`, the fonts, `Panel`, `Button`, `IconButton`, `Tabs`, `List`, `Grid`, `Bar`, `Card`, `Modal`, `Toast`, `Portrait`, and the gallery page |
| `script` | Steps that drive the app as a player would. Built-in ones are in `scripts/` |

## The toolkit

A widget is a bundle a screen spawns, with its own marker added: `parent.spawn((button(&fonts, "Start"),
StartRun))`. It says what happened through a `UiEvent` message, and the screen issues any `Command`
(spec 10 §3.8). `src/ui/` cannot name the sim, and it runs with none (`tests/ui_fence.rs`, `tests/toolkit.rs`).

- **The look** is all in `ui/theme.rs` (`[PRES-060]`). `tests/ui_fence.rs` refuses a colour, a pixel size,
  a font size or a bare `Text::new` anywhere else, examples included.
- **Fonts:** Alegreya (OFL, `assets/fonts/`) is built into the binary. On wenilla the client's Friz
  Quadrata takes over when it has loaded, already-spawned text included. The stub keeps Alegreya, as it
  reads no client.
- **Portraits** ask the port for an `ImageHandle`, and `PortImages` is the seam from each renderer's
  registry to a Bevy image, which is the only code that knows both registries. `PortImage.crop` is applied there.
- **Keyboard** (`[PRES-062]`): the arrows move the focus and `Enter` presses. `Tab` and `1–6` belong to
  a `Tabs` row with `hotkeys`, except that inside a modal `Tab` moves the focus, which stays trapped. `Esc`
  answers the top modal `false`. A screen's root needs a `TabGroup` for its buttons to be reachable.

`just gallery` saves every widget at 1280×720 and 2560×1440 at the slider's two ends, in `target/gallery/`,
with no window. On wenilla it takes `--window --renderer wenilla --data DIR --features renderer-wenilla`.
`tests/toolkit.rs` measures the layout in Alegreya, as the client's font is not in the repo. Friz Quadrata
is wider, and has only been checked by eye, on the Windows build at 1280×720 and 1.5×.

## Diagnostics

`F3` opens the panel in any state, and `FatalError` opens it unasked. Every field of spec 10 §3.10 has
a row, and one with nothing to say reads `n/a`, so the block keeps its shape: presented tick, lead and
timeline depth wait for the player (task 4.2.1), and the save slot and last autosave for task 4.6.1. Open,
it rereads four times a second, and that is the only snapshot it takes (`[PRES-100]`). Bevy's own
plugins give the frame times and, on native, RSS. A page reports wasm memory, not the JS heap, as
`performance.memory` is Chrome's alone. The commit comes from `build.rs`.

*Copy diagnostics* pipes to `clip`, `pbcopy`, `wl-copy`, `xclip`, `xsel` or `clip.exe`, whichever works,
and uses `navigator.clipboard` in a page, with a toast either way. If none works the toast says why and the
text goes to the log. `clip` takes the console's code page, so a non-ASCII path can come out wrong on Windows.

## Running it

```
just dev                              # a window on the stub; stops at the main menu
just dev --script smoke               # walks every state, one frame each, then exits
just smoke                            # both scripts, no window, no GPU ([PRES-110])
cargo test -p idle-app                # the same, plus what the scripts cannot show
```

Flags: `--content DIR` (`IDLE_CONTENT`), `--data DIR` (`IDLE_DATA`), `--renderer stub|wenilla`
(`IDLE_RENDERER`), `--seed N`, `--script smoke|fatal|FILE`, `--headless`.

**Features:** `renderer-stub` is on by default and names what is always built, since the stub is also
the fallback (`[ARCH-031]`, `[PRES-014]`). `renderer-wenilla` adds the engine, and `just check-wenilla`
is what builds it, so `just check` stays free of it (Phase 3 D3). With it, wenilla is the default
unless `--headless` or `--renderer stub`. Asking for wenilla in a build without it is a `FatalError`.

## Not yet

- Settings' way to the diagnostics panel: task 4.5.6 sends `ToggleDiagnostics`.
- The browser: `?stub=1` is read, but a page has no way to get content until task 4.4.2, so it stops
  in `FatalError`.
- The GPU probe in `[PRES-014]`'s default: task 4.4.1.
- `OfflineReport` is a placeholder that a script can enter, and it simulates nothing: task 4.6.4.
  `Continue` reuses the save in memory until task 4.6.1.
- A person cannot drive the screens: they are still lines of text, and the toolkit reaches them in task
  4.3.3 and section 4.5.
- `Tooltip` is task 4.5.4 and `FloatingText` task 4.3.4. Toasts for refused commands are task 4.2.3.
- The UI scale slider: `UiScale` is honoured and `theme::clamp_ui_scale` has its range, and the Settings
  screen sets it in section 4.5.
