// expect: use of a disallowed method
pub fn probe() -> bool {
    std::thread::available_parallelism().is_ok()
}
