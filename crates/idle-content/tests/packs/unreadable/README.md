# unreadable test pack

`dangling.json` is a symlink to a file that does not exist, so reading it
fails. `src/validate_coverage.rs` loads this directory to reach the loader's
"cannot read file" diagnostic (task 1.1.11). Unix only: a Windows checkout
turns the link into a plain file.
