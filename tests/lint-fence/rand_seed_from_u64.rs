// expect: rand_core::SeedableRng::seed_from_u64
// deps: rand_core rand_pcg
pub fn probe() -> rand_pcg::Pcg32 {
    use rand_core::SeedableRng as _;
    rand_pcg::Pcg32::seed_from_u64(1)
}
