// expect: use of a disallowed method
pub fn probe() {
    let _ = std::process::Command::new("date");
}
