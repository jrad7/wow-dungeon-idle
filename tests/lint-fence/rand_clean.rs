// expect: clean
// deps: rand_core rand_pcg
// Control: naming the stream type and reading its state is allowed.
pub fn probe(g: &rand_pcg::Pcg32) -> u64 {
    g.state()
}
