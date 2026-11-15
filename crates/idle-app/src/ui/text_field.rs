//! `TextField`: one line of typed text, such as hero creation's name (spec 10 §3.7). Bevy 0.18 has no text
//! input of its own, so this is the least that works: a focusable frame that takes the characters typed while
//! it has the focus, `Backspace` to remove one, and a bar to show where they go.
//!
//! A click or the arrow keys give it the focus like any button, and `Enter` stays a press. It says
//! [`UiEvent::Edited`]; the screen reads [`TextValue`] and decides what the text means.

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::prelude::*;

use super::UiEvent;
use super::button::UiButton;
use super::fonts::UiFonts;
use super::theme;

/// A field, and how many characters it takes.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextField {
    pub max_chars: usize,
}

/// What a field holds.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct TextValue(pub String);

/// The field's text node, which shows the value and the bar.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FieldText;

/// A field holding `text`.
pub fn text_field(fonts: &UiFonts, text: impl Into<String>, max_chars: usize) -> impl Bundle {
    let text = text.into();
    (
        TextField { max_chars },
        TextValue(text.clone()),
        Button,
        UiButton::default(),
        TabIndex(0),
        Node {
            width: px(theme::FIELD_WIDTH),
            padding: UiRect::axes(px(theme::SPACE_M), px(theme::SPACE_S)),
            border: UiRect::all(px(theme::BORDER_WIDTH)),
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(theme::SLOT),
        BorderColor::all(theme::BORDER),
        // `InputBoxTemplate`'s border in Native (issue #37, `[PRES-129]`).
        super::look::NativeSkin(super::skin::Skin::Art(super::skin::Part::InputBorder)),
        Outline::new(px(0), px(0), theme::TRANSPARENT),
        children![(
            FieldText,
            theme::text(fonts, text, theme::FONT_BODY, theme::TEXT)
        )],
    )
}

/// What one key does to `text`: `true` if it changed.
fn edit(text: &mut String, max_chars: usize, key: &KeyboardInput) -> bool {
    if key.state != ButtonState::Pressed {
        return false;
    }
    if key.logical_key == Key::Backspace {
        return text.pop().is_some();
    }
    let typed = match (&key.text, &key.logical_key) {
        (Some(typed), _) => typed.as_str(),
        (None, Key::Character(typed)) => typed.as_str(),
        _ => return false,
    };
    let mut changed = false;
    for c in typed.chars().filter(|c| !c.is_control()) {
        if text.chars().count() >= max_chars {
            break;
        }
        text.push(c);
        changed = true;
    }
    changed
}

/// Keys typed go to the focused field.
pub(crate) fn type_into_fields(
    mut keys: MessageReader<KeyboardInput>,
    focus: Res<InputFocus>,
    mut fields: Query<(&TextField, &mut TextValue)>,
    mut events: MessageWriter<UiEvent>,
) {
    let Some(entity) = focus.0 else {
        keys.clear();
        return;
    };
    let Ok((field, mut value)) = fields.get_mut(entity) else {
        keys.clear();
        return;
    };
    let mut changed = false;
    for key in keys.read() {
        changed |= edit(&mut value.0, field.max_chars, key);
    }
    if changed {
        events.write(UiEvent::Edited(entity));
    }
}

/// The text follows the value, with a bar while the field has the focus.
pub(crate) fn show_fields(
    focus: Res<InputFocus>,
    fields: Query<(Entity, Ref<TextValue>, &Children), With<TextField>>,
    mut texts: Query<&mut Text, With<FieldText>>,
) {
    for (entity, value, children) in &fields {
        if !value.is_changed() && !focus.is_changed() {
            continue;
        }
        let shown = if focus.0 == Some(entity) {
            format!("{}|", value.0)
        } else {
            value.0.clone()
        };
        for child in children {
            if let Ok(mut text) = texts.get_mut(*child) {
                text.set_if_neq(Text(shown.clone()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(logical_key: Key, text: Option<&str>) -> KeyboardInput {
        KeyboardInput {
            key_code: KeyCode::KeyA,
            logical_key,
            state: ButtonState::Pressed,
            text: text.map(Into::into),
            repeat: false,
            window: Entity::PLACEHOLDER,
        }
    }

    // Spec 10 §3.7's name field: letters go in up to the limit, Backspace takes one out, control keys and
    // releases do nothing.
    #[test]
    fn a_field_takes_what_is_typed() {
        let mut text = String::new();
        assert!(edit(
            &mut text,
            3,
            &key(Key::Character("a".into()), Some("a"))
        ));
        assert!(edit(&mut text, 3, &key(Key::Character("b".into()), None)));
        assert!(edit(
            &mut text,
            3,
            &key(
                Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
                Some("ç")
            )
        ));
        assert!(!edit(
            &mut text,
            3,
            &key(Key::Character("d".into()), Some("d"))
        ));
        assert_eq!(text, "abç");
        assert!(edit(&mut text, 3, &key(Key::Backspace, None)));
        assert_eq!(text, "ab");
        assert!(!edit(&mut text, 3, &key(Key::Enter, Some("\r"))));
        let mut released = key(Key::Character("z".into()), Some("z"));
        released.state = ButtonState::Released;
        assert!(!edit(&mut text, 3, &released));
        assert_eq!(text, "ab");
    }
}
