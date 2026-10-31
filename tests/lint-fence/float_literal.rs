// expect: floating-point arithmetic detected
pub fn probe(n: i32) -> i32 {
    let half = 0.5;
    if half * 2.0 > 0.0 { n } else { 0 }
}
