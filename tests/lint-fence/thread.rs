// expect: use of a disallowed method
pub fn probe() {
    let _ = std::thread::spawn(|| ());
}
