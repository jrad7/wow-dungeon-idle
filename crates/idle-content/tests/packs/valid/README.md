# valid test pack

The smallest pack that passes `validate --strict` with no warnings.
Used by `tests/loader.rs`; `tests/packs/broken/` layers deliberate errors on top.
Also exercises: an `overrides/` creature replacing a `generated/` one, a skipped
`kind: path` file with floats, a skipped non-JSON spawns file, and this README.
