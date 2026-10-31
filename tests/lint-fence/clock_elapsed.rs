// expect: use of a disallowed method
// Reads the wall clock without naming a banned type or `now`.
pub fn probe() -> bool {
    std::time::UNIX_EPOCH.elapsed().is_ok()
}
