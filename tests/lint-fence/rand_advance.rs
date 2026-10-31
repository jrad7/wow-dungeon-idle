// expect: rand_pcg::Lcg64Xsh32::advance
// deps: rand_core rand_pcg
pub fn probe(g: &mut rand_pcg::Pcg32) {
    g.advance(3);
}
