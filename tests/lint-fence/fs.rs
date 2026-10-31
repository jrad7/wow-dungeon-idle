// expect: use of a disallowed method
// crates: idle-sim
pub fn probe() -> bool {
    std::fs::read("save.json").is_ok()
}
