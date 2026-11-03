//! The renderer port implemented on the wenilla fork's engine, `benilla-world`.
//!
//! Implements spec 01 §4.4 and ADR-0006; the pin is in `WENILLA.md`. Tags: ARCH-001, ARCH-030.
//!
//! Task 3.0.3 admits the crate and proves the link with [`observe_current_map`]. The port itself
//! arrives from task 3.2.1, which also replaces this system.

use benilla_world::world_map::CurrentMap;
use bevy::prelude::*;

/// The engine map [`observe_current_map`] last saw, if any.
#[derive(Resource, Default, Debug, PartialEq, Eq)]
pub struct ObservedMap(pub Option<u32>);

/// Copies the engine's [`CurrentMap`] into [`ObservedMap`]. The resource is absent until the
/// engine's startup or a game seeds it.
pub fn observe_current_map(map: Option<Res<CurrentMap>>, mut seen: ResMut<ObservedMap>) {
    seen.0 = map.map(|map| map.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    // [ARCH-030] The adapter links the engine: a system on an engine resource runs in an `App`.
    #[test]
    fn a_system_reads_the_engines_current_map() {
        let mut app = App::new();
        app.init_resource::<ObservedMap>()
            .add_systems(Update, observe_current_map);

        app.update();
        assert_eq!(app.world().resource::<ObservedMap>().0, None);

        app.insert_resource(CurrentMap(36));
        app.update();
        assert_eq!(app.world().resource::<ObservedMap>().0, Some(36));
    }
}
