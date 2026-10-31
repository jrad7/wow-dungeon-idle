// expect: use of a disallowed method
// crates: idle-sim
pub fn probe() -> bool {
    std::path::Path::new("save.json").exists()
}
