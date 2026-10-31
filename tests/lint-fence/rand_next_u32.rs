// expect: rand_core::Rng::next_u32
// deps: rand_core rand_pcg
pub fn probe(g: &mut rand_pcg::Pcg32) -> u32 {
    use rand_core::Rng as _;
    g.next_u32()
}
