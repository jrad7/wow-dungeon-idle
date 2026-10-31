// expect: use of a disallowed method
pub fn probe() -> bool {
    std::env::var("SEED").is_ok()
}
