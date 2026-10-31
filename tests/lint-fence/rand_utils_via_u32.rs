// expect: rand_core::utils::next_u64_via_u32
// deps: rand_core rand_pcg
pub fn probe(g: &mut rand_pcg::Pcg32) -> u64 {
    rand_core::utils::next_u64_via_u32(g).unwrap_or(0)
}
