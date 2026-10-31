// expect: rand_pcg::Lcg128Xsl64::new
// deps: rand_core rand_pcg
pub fn probe() -> rand_pcg::Pcg64 {
    rand_pcg::Pcg64::new(1, 2)
}
