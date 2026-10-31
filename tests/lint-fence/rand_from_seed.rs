// expect: rand_core::SeedableRng::from_seed
// deps: rand_core rand_pcg
pub fn probe() -> rand_pcg::Pcg32 {
    use rand_core::SeedableRng as _;
    rand_pcg::Pcg32::from_seed([1; 16])
}
