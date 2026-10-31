// expect: use of a disallowed method
// idle-content may read a pack from disk (spec 01 §4.1) but never writes.
pub fn probe() -> bool {
    std::fs::write("save.json", b"").is_ok()
}
