// expect: rand_core::utils::next_word_via_fill
// deps: rand_core rand_pcg
pub fn probe(g: &mut rand_pcg::Pcg32) -> u32 {
    rand_core::utils::next_word_via_fill::<u32, _>(g).unwrap_or(0)
}
