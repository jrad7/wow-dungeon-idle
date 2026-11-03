//! Reads the real client: every test here is owner-only (`[TEST-081]`).
//!
//! `IDLE_DATA=/mnt/h/WOW-IDLE/Data cargo test -p idle-render-wenilla --test client_tables -- --ignored`

use std::path::PathBuf;

use idle_render::AnimationId;

// Spec 10 §3.3: the port's ids are the client's.
#[test]
#[ignore = "owner: needs a 1.12.1 client's Data folder in IDLE_DATA"]
fn the_animation_table_matches_the_clients_animation_data() {
    let data = PathBuf::from(std::env::var_os("IDLE_DATA").expect("IDLE_DATA"));
    let mut chain = benilla_formats::open_chain(&data).expect("the client's archives");
    let catalog = benilla_formats::load_anim_data_catalog(&mut chain).expect("AnimationData.dbc");
    let wrong: Vec<_> = AnimationId::TABLE
        .iter()
        .filter(|(id, name)| catalog.name(id.0) != Some(*name))
        .map(|(id, name)| (id.0, *name, catalog.name(id.0).map(str::to_owned)))
        .collect();
    assert_eq!(wrong, [], "(id, our name, the client's name)");
}
