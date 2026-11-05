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
| `render` | The renderer resource and the run's interior (`[PRES-003]`). Task 4.3.1 builds the scene here |
| `screens` | `Boot`, the placeholder screens, `Intent`, and the command path (`[PRES-111]`) |
| `script` | Steps that drive the app as a player would. Built-in ones are in `scripts/` |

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

- The browser: `?stub=1` is read, but a page has no way to get content until task 4.4.2, so it stops
  in `FatalError`.
- The GPU probe in `[PRES-014]`'s default: task 4.4.1.
- `OfflineReport` is a placeholder that a script can enter, and it simulates nothing: task 4.6.4.
  `Continue` reuses the save in memory until task 4.6.1.
- A person cannot drive the screens, as they have no buttons: task 4.1.2 onward.
