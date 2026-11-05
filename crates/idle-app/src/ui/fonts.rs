//! The UI font (spec 10 §3.8, §7 Q5): the bundled OFL one, built into the binary so that it needs no
//! file and works on the stub and in a page, then the client's Friz Quadrata if a renderer can read it.

use bevy::prelude::*;

/// Alegreya, under `assets/fonts/` with its licence.
const BUNDLED: &[u8] = include_bytes!("../../../../assets/fonts/Alegreya-Variable.ttf");

/// The font every screen's text uses.
#[derive(Resource, Clone, Debug)]
pub struct UiFonts {
    pub body: Handle<Font>,
}

/// The client's font on its way, put here by whatever renderer can read the client. It takes over
/// once it has loaded, and if it fails the bundled one simply stays.
#[derive(Resource, Clone, Debug)]
pub struct ClientFont(pub Handle<Font>);

/// The bundled font, or Bevy's own default if the bytes will not parse, which a test rules out.
pub(crate) fn bundled(fonts: &mut Assets<Font>) -> Handle<Font> {
    Font::try_from_bytes(BUNDLED.to_vec())
        .map_or_else(|_| Handle::default(), |font| fonts.add(font))
}

/// Moves the UI, and whatever text it has already spawned, onto the client's font when it arrives.
pub(crate) fn adopt_client_font(
    mut commands: Commands,
    client: Res<ClientFont>,
    server: Res<AssetServer>,
    assets: Res<Assets<Font>>,
    mut fonts: ResMut<UiFonts>,
    mut texts: Query<&mut TextFont>,
) {
    if assets.contains(&client.0) {
        let old = std::mem::replace(&mut fonts.body, client.0.clone());
        for mut text in &mut texts {
            if text.font == old {
                text.font = client.0.clone();
            }
        }
        commands.remove_resource::<ClientFont>();
    } else if server
        .get_load_state(client.0.id())
        .is_some_and(|state| state.is_failed())
    {
        warn!("the client's font failed to load; keeping the bundled one");
        commands.remove_resource::<ClientFont>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Spec 10 §7 Q5: the bundled bytes are a font.
    #[test]
    fn the_bundled_font_parses() {
        assert!(Font::try_from_bytes(BUNDLED.to_vec()).is_ok());
    }
}
