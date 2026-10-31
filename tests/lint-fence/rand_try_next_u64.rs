// expect: rand_core::TryRng::try_next_u64
// deps: rand_core rand_pcg
pub fn probe(g: &mut rand_pcg::Pcg32) -> u64 {
    use rand_core::TryRng as _;
    g.try_next_u64().unwrap_or(0)
}
