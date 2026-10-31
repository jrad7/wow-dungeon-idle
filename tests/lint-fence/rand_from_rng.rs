// expect: rand_core::SeedableRng::from_rng
// deps: rand_core rand_pcg
pub fn probe(g: &mut rand_pcg::Pcg32) -> rand_pcg::Pcg32 {
    use rand_core::SeedableRng as _;
    rand_pcg::Pcg32::from_rng(g)
}
