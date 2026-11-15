//! `Toast`: notices that go away by themselves (spec 10 §3.8). Write a [`ShowToast`] from anywhere, and
//! a click dismisses one. A persistent one stays until clicked, as a failed autosave's must
//! (`[PRES-071]`). A toast may carry one button of its own, a [`ToastAction`], which says
//! [`UiEvent::Pressed`](super::UiEvent::Pressed) like any button: the failed autosave's Export (spec 11
//! §3.8).

use bevy::prelude::*;

use super::fonts::UiFonts;
use super::theme;

/// How a toast looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Warning,
}

/// Ask for a toast.
#[derive(Message, Clone, Debug, PartialEq)]
pub struct ShowToast {
    pub text: String,
    pub kind: ToastKind,
    pub persistent: bool,
    /// A button in the toast: its label, and the [`ToastAction`] it carries.
    pub action: Option<(String, &'static str)>,
}

/// A button inside a toast, and what it is for; the screen that asked for it reads the press.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToastAction(pub &'static str);

impl ShowToast {
    pub fn info(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: ToastKind::Info,
            persistent: false,
            action: None,
        }
    }

    pub fn warning(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: ToastKind::Warning,
            persistent: false,
            action: None,
        }
    }

    /// Stays until clicked.
    pub fn persistent(mut self) -> Self {
        self.persistent = true;
        self
    }

    /// With a button labelled `label`, which carries `ToastAction(tag)`.
    pub fn with_action(mut self, label: impl Into<String>, tag: &'static str) -> Self {
        self.action = Some((label.into(), tag));
        self
    }
}

/// A toast on screen.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Toast {
    /// Seconds left; `None` stays until clicked.
    pub left: Option<f32>,
}

/// Where toasts stack, the newest last.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ToastStack;

pub(crate) fn spawn_toast_stack(mut commands: Commands) {
    commands.spawn((
        ToastStack,
        Node {
            position_type: PositionType::Absolute,
            right: px(theme::SPACE_M),
            bottom: px(theme::SPACE_M),
            width: px(theme::TOAST_WIDTH),
            max_width: percent(50),
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::SPACE_S),
            ..default()
        },
        GlobalZIndex(theme::Z_TOAST),
    ));
}

/// Which toasts must go for `incoming` more to fit: the oldest that would time out, and only then
/// the oldest that would not. `toasts` is oldest first, holding whether each is persistent.
fn evicted(toasts: &[(Entity, bool)], incoming: usize) -> Vec<Entity> {
    let over = (toasts.len() + incoming).saturating_sub(theme::TOAST_MAX);
    let passing = toasts.iter().filter(|(_, persistent)| !*persistent);
    let staying = toasts.iter().filter(|(_, persistent)| *persistent);
    passing.chain(staying).take(over).map(|(e, _)| *e).collect()
}

pub(crate) fn show_toasts(
    mut requests: MessageReader<ShowToast>,
    mut commands: Commands,
    fonts: Res<UiFonts>,
    stacks: Query<(Entity, Option<&Children>), With<ToastStack>>,
    toasts: Query<&Toast>,
) {
    if requests.is_empty() {
        return;
    }
    let Ok((stack, children)) = stacks.single() else {
        requests.clear();
        return;
    };
    let wanted: Vec<&ShowToast> = requests.read().collect();
    let standing: Vec<(Entity, bool)> = children
        .into_iter()
        .flatten()
        .filter_map(|child| {
            toasts
                .get(*child)
                .ok()
                .map(|toast| (*child, toast.left.is_none()))
        })
        .collect();
    for entity in evicted(&standing, wanted.len()) {
        commands.entity(entity).try_despawn();
    }
    // A burst bigger than the stack keeps its newest.
    let skip = wanted.len().saturating_sub(theme::TOAST_MAX);
    for toast in wanted.into_iter().skip(skip) {
        let colour = match toast.kind {
            ToastKind::Info => theme::TOAST_INFO,
            ToastKind::Warning => theme::TOAST_WARNING,
        };
        let spawned = commands
            .spawn((
                ChildOf(stack),
                Toast {
                    left: (!toast.persistent).then_some(theme::TOAST_SECS),
                },
                Button,
                super::button::UiButton::default(),
                Node {
                    padding: UiRect::all(px(theme::SPACE_M)),
                    border: UiRect::all(px(theme::BORDER_WIDTH)),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(theme::SPACE_S),
                    ..default()
                },
                BackgroundColor(colour),
                BorderColor::all(theme::BORDER),
                // The tooltip's frame in Native (issue #37, `[PRES-129]`).
                super::look::NativeSkin(super::skin::Skin::Tooltip),
                Outline::new(px(0), px(0), theme::TRANSPARENT),
                children![theme::text(
                    &fonts,
                    toast.text.clone(),
                    theme::FONT_BODY,
                    theme::TEXT
                )],
            ))
            .id();
        if let Some((label, tag)) = &toast.action {
            commands.spawn((
                ChildOf(spawned),
                super::button::button(&fonts, label.clone()),
                ToastAction(tag),
            ));
        }
    }
}

/// Runs each toast's time down.
pub(crate) fn expire_toasts(
    time: Res<Time>,
    mut commands: Commands,
    mut toasts: Query<(Entity, &mut Toast)>,
) {
    for (entity, mut toast) in &mut toasts {
        let Some(left) = toast.left else {
            continue;
        };
        let left = left - time.delta_secs();
        if left <= 0.0 {
            commands.entity(entity).try_despawn();
        } else {
            toast.left = Some(left);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entities(count: u32) -> Vec<Entity> {
        (0..count)
            .map(|index| Entity::from_raw_u32(index + 1).expect("an index"))
            .collect()
    }

    #[test]
    fn nothing_goes_while_there_is_room() {
        let e = entities(2);
        assert!(evicted(&[(e[0], false), (e[1], true)], 1).is_empty());
    }

    // [PRES-071] A warning that must stay outlives a notice that was going to leave anyway, however
    // old it is.
    #[test]
    fn the_oldest_passing_toast_goes_first() {
        let e = entities(5);
        let standing = [
            (e[0], true),
            (e[1], false),
            (e[2], false),
            (e[3], true),
            (e[4], false),
        ];
        assert_eq!(evicted(&standing, 1), [e[1]]);
        assert_eq!(evicted(&standing, 4), [e[1], e[2], e[4], e[0]]);
    }
}
