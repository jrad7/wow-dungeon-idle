// expect: rand_pcg::Lcg64Xsh32::new
// deps: rand_core rand_pcg
pub fn probe() -> rand_pcg::Pcg32 {
    rand_pcg::Pcg32::new(1, 2)
}
