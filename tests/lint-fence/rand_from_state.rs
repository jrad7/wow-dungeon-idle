// expect: rand_pcg::Lcg64Xsh32::from_state
// deps: rand_core rand_pcg
pub fn probe() -> rand_pcg::Pcg32 {
    rand_pcg::Pcg32::from_state(1, 2)
}
