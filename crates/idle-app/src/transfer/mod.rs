//! Export, import and the manual slots (spec 11 §3.3, §3.4, §3.8; spec 10 §3.7, §3.9).
//!
//! Settings' Saves rows and the main menu's slot cards carry [`SaveButton`]s: save the game to a manual
//! slot, export the game or a slot, delete a slot, import. Export and import open a panel over the
//! screen ([`Transfer`]). An export is `idle_sim::save::export_bytes`' line (`[SAVE-030]`), copied to the
//! clipboard or kept as `wdi-save-<guild>-<yyyymmdd>.txt` (`files`). An import reads pasted text or a
//! file, and `idle_sim::save::import` migrates and reconciles it into a preview before anything is
//! written (`[SAVE-031]`); a refusal is its typed error, on screen, and touches no slot (`[SAVE-003]`).
//! Writing it to a slot that holds a save, saving over one, and deleting one each ask first. Imports go
//! to the three manual slots, which no autosave overwrites.
//!
//! A failed autosave's toast carries an Export button that opens the game's export (`[SAVE-070]`).

pub mod files;
pub mod inbox;
mod page;

use bevy::ecs::system::SystemParam;
use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use idle_sim::Phase;
use idle_sim::save::{ImportPreview, Style};

pub use files::{Files, Picked};

use crate::clipboard::{Clipboard, Pasted};
use crate::config::AppConfig;
use crate::menu::{ago, played};
use crate::page::{say, say_err};
use crate::saves::{MANUAL_SLOTS, SaveSlot, Saves, SlotInfo, now_unix};
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::ui::{
    Disabled, ModalSpec, ModalStack, NativeSkin, ShowToast, Skin, ToastAction, UiButton, UiEvent,
    UiFonts, button, modal, panel, theme, wrap_row,
};

/// The [`ToastAction`] a failed autosave's Export button carries.
pub const EXPORT_ACTION: &str = "export-game";

/// The most export files native's import lists.
const FILES_SHOWN: usize = 8;

/// How much of an export the panel shows.
const SHOWN_CHARS: usize = 64;

/// What a save button does.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum SaveButton {
    /// Opens the export of the game in memory.
    ExportGame,
    /// Opens the export of a slot's bytes, which need not load (`[SAVE-070]`).
    ExportSlot(SaveSlot),
    /// Saves the game in memory to a manual slot.
    SaveTo(u8),
    Delete(SaveSlot),
    OpenImport,
    /// The export panel's.
    Copy,
    Download,
    /// The import panel's.
    Paste,
    FromFile,
    /// One of the export files listed to import.
    OpenFile(String),
    /// The manual slot the import goes to.
    Target(u8),
    /// Writes the import to its slot, and opens it if `load`.
    Write {
        load: bool,
    },
}

/// The panel over the screen, if one is open.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct Transfer {
    pub panel: Panel,
}

impl Transfer {
    pub fn is_open(&self) -> bool {
        self.panel != Panel::Closed
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Closed,
    Export(Export),
    Import(Import),
}

/// An export to copy or keep as a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Export {
    /// "This game" or the slot's name.
    pub what: String,
    pub guild: String,
    pub file_name: String,
    /// `WDI1:…`.
    pub text: String,
    pub status: Option<Status>,
}

/// An import on its way to a slot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Import {
    /// What the text read as: its preview, or why it was refused.
    pub read: Option<Result<Ready, String>>,
    /// The manual slot it goes to.
    pub target: u8,
    /// The export files there are to choose from, once asked.
    pub files: Option<Vec<String>>,
    /// The page has been asked for text and has not answered.
    pub waiting: bool,
    pub status: Option<Status>,
}

/// An import that loaded, and is not written yet (`[SAVE-031]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ready {
    /// What the slot is given: the save as exported.
    pub bytes: Vec<u8>,
    pub preview: ImportPreview,
}

/// A line saying how the last action went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub text: String,
    pub good: bool,
}

impl Status {
    fn good(text: impl Into<String>) -> Option<Self> {
        Some(Self {
            text: text.into(),
            good: true,
        })
    }

    fn bad(text: impl Into<String>) -> Option<Self> {
        Some(Self {
            text: text.into(),
            good: false,
        })
    }
}

/// The open panel's root.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransferRoot;

/// The open panel, closed by its button or `Esc`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransferPanel;

/// The line in the import panel that says why a text was refused, or what it holds.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImportVerdict;

/// What a confirm modal is asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    SaveTo(u8),
    Delete(SaveSlot),
    Write { slot: u8, load: bool },
}

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Asked(Option<(Entity, Pending)>);

pub(crate) fn plugin(app: &mut App) {
    let headless = app.world().resource::<AppConfig>().headless;
    app.init_resource::<Transfer>()
        .init_resource::<Asked>()
        .insert_resource(Files::for_run(headless))
        .add_systems(
            Update,
            (close_on_state_change, read_presses, build_panel)
                .chain()
                .run_if(not(in_state(AppState::Boot))),
        );
}

/// What a slot holds, in a line: the guild and when it was saved, or that it is empty or damaged.
pub fn slot_line(info: Option<&SlotInfo>, now: i64) -> String {
    match info.map(|info| &info.read) {
        None => "Empty".to_owned(),
        Some(Ok(read)) => {
            let guild = if read.summary.guild_name.is_empty() {
                "No guild"
            } else {
                read.summary.guild_name.as_str()
            };
            format!(
                "{guild}, level {}, saved {}",
                read.summary.guild_level,
                ago(now.saturating_sub(read.last_seen_unix))
            )
        }
        Some(Err(_)) => "Damaged: cannot be read".to_owned(),
    }
}

/// Whose save `slot` holds, if it holds one.
fn holder(saves: &Saves, slot: SaveSlot) -> Option<String> {
    let info = saves.list().into_iter().find(|info| info.slot == slot)?;
    Some(match info.read {
        Ok(read) if !read.summary.guild_name.is_empty() => {
            format!("{}'s save", read.summary.guild_name)
        }
        Ok(_) => "a save".to_owned(),
        Err(_) => "a damaged save".to_owned(),
    })
}

/// A panel never outlives the screen it was opened on.
fn close_on_state_change(
    state: Res<State<AppState>>,
    mut transfer: ResMut<Transfer>,
    mut asked: ResMut<Asked>,
) {
    if state.is_changed() && !state.is_added() {
        if transfer.is_open() {
            transfer.panel = Panel::Closed;
        }
        asked.0 = None;
    }
}

/// What a press may need.
#[derive(SystemParam)]
struct Act<'w, 's> {
    commands: Commands<'w, 's>,
    fonts: Res<'w, UiFonts>,
    /// Absent in `FatalError`, where nothing imports.
    content: Option<Res<'w, Content>>,
    session: Option<ResMut<'w, Session>>,
    saves: ResMut<'w, Saves>,
    clipboard: ResMut<'w, Clipboard>,
    files: ResMut<'w, Files>,
    transfer: ResMut<'w, Transfer>,
    asked: ResMut<'w, Asked>,
    toasts: MessageWriter<'w, ShowToast>,
    intents: MessageWriter<'w, Intent>,
    state: Res<'w, State<AppState>>,
}

/// Presses, answers, `Esc`, `Ctrl+V`, and what the page has sent.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn read_presses(
    mut act: Act,
    mut events: MessageReader<UiEvent>,
    buttons: Query<&SaveButton, Without<Disabled>>,
    actions: Query<(&ToastAction, &ChildOf)>,
    panels: Query<(), With<TransferPanel>>,
    keys: Res<ButtonInput<KeyCode>>,
    modals: Res<ModalStack>,
) {
    for text in inbox::drain() {
        match text {
            Ok(text) => act.read_text(&text),
            Err(why) => act.import_status(Status::bad(why)),
        }
    }
    if act.transfer.is_open() && !modals.any() {
        if keys.just_pressed(KeyCode::Escape) {
            act.transfer.panel = Panel::Closed;
        }
        let ctrl = keys.any_pressed([
            KeyCode::ControlLeft,
            KeyCode::ControlRight,
            KeyCode::SuperLeft,
            KeyCode::SuperRight,
        ]);
        if ctrl
            && keys.just_pressed(KeyCode::KeyV)
            && matches!(act.transfer.panel, Panel::Import(_))
        {
            act.press(SaveButton::Paste);
        }
    }
    for event in events.read() {
        match *event {
            UiEvent::Closed(entity) if panels.contains(entity) => {
                act.transfer.panel = Panel::Closed;
            }
            UiEvent::Answered { modal, confirmed } => {
                if let Some((asked, pending)) = act.asked.0
                    && asked == modal
                {
                    act.asked.0 = None;
                    if confirmed {
                        act.confirmed(pending);
                    }
                }
            }
            UiEvent::Pressed(entity) => {
                if let Ok((ToastAction(tag), toast)) = actions.get(entity) {
                    if *tag == EXPORT_ACTION {
                        act.commands.entity(toast.parent()).try_despawn();
                        act.open_game_export();
                    }
                } else if let Ok(pressed) = buttons.get(entity) {
                    act.press(pressed.clone());
                }
            }
            _ => {}
        }
    }
}

impl Act<'_, '_> {
    fn press(&mut self, pressed: SaveButton) {
        match pressed {
            SaveButton::ExportGame => self.open_game_export(),
            SaveButton::ExportSlot(slot) => match self.saves.store().load(slot) {
                Ok(bytes) => self.open_export(slot.label(), &bytes),
                Err(error) => {
                    self.toasts.write(ShowToast::warning(format!(
                        "{slot} does not export: {error}"
                    )));
                }
            },
            SaveButton::SaveTo(n) => match holder(&self.saves, SaveSlot::Manual(n)) {
                Some(held) => {
                    let slot = SaveSlot::Manual(n);
                    self.ask(
                        Pending::SaveTo(n),
                        format!("Replace {slot}?"),
                        format!("{slot} holds {held}. Saving this game there takes its place."),
                        "Replace",
                    );
                }
                None => self.save_to(n),
            },
            SaveButton::Delete(slot) => {
                let held = holder(&self.saves, slot).unwrap_or_else(|| "nothing".to_owned());
                self.ask(
                    Pending::Delete(slot),
                    format!("Delete {slot}?"),
                    format!(
                        "{slot} holds {held}, which is gone for good once deleted. Export it first \
                         to keep a copy."
                    ),
                    "Delete",
                );
            }
            SaveButton::OpenImport => {
                let target = (0..MANUAL_SLOTS)
                    .find(|n| holder(&self.saves, SaveSlot::Manual(*n)).is_none())
                    .unwrap_or(0);
                self.transfer.panel = Panel::Import(Import {
                    target,
                    ..Import::default()
                });
            }
            SaveButton::Copy => {
                if let Panel::Export(export) = &mut self.transfer.panel {
                    export.status = match self.clipboard.copy(&export.text) {
                        Ok(()) => Status::good("Copied to the clipboard."),
                        Err(why) => Status::bad(format!("Not copied: {why}")),
                    };
                }
            }
            SaveButton::Download => {
                if let Panel::Export(export) = &mut self.transfer.panel {
                    export.status = match self.files.offer(&export.file_name, &export.text) {
                        Ok(place) => {
                            say!("export: {place}");
                            Status::good(format!("Exported: {place}."))
                        }
                        Err(why) => Status::bad(format!("Not saved: {why}")),
                    };
                }
            }
            SaveButton::Paste => match self.clipboard.paste() {
                Pasted::Text(text) => self.read_text(&text),
                Pasted::Failed(why) => {
                    self.import_status(Status::bad(format!("Nothing pasted: {why}")))
                }
                Pasted::Later => self.wait(),
            },
            SaveButton::FromFile => match self.files.pick() {
                Ok(Picked::Later) => self.wait(),
                Ok(Picked::Listed(names)) => {
                    let place = self.files.place();
                    if let Panel::Import(import) = &mut self.transfer.panel {
                        import.status = match (names.is_empty(), place) {
                            (true, Some(place)) => {
                                Status::bad(format!("No export files in {place}."))
                            }
                            (true, None) => Status::bad("No export files."),
                            (false, _) => None,
                        };
                        import.files = Some(names);
                    }
                }
                Err(why) => self.import_status(Status::bad(format!("No file: {why}"))),
            },
            SaveButton::OpenFile(name) => match self.files.read(&name) {
                Ok(text) => self.read_text(&text),
                Err(why) => self.import_status(Status::bad(format!("Not read: {why}"))),
            },
            SaveButton::Target(n) => {
                if let Panel::Import(import) = &mut self.transfer.panel {
                    import.target = n;
                }
            }
            SaveButton::Write { load } => {
                let Panel::Import(import) = &self.transfer.panel else {
                    return;
                };
                if !matches!(import.read, Some(Ok(_))) {
                    return;
                }
                let n = import.target;
                let slot = SaveSlot::Manual(n);
                match holder(&self.saves, slot) {
                    Some(held) => self.ask(
                        Pending::Write { slot: n, load },
                        format!("Replace {slot}?"),
                        format!("{slot} holds {held}. The import takes its place."),
                        "Replace",
                    ),
                    None => self.write_import(n, load),
                }
            }
        }
    }

    fn confirmed(&mut self, pending: Pending) {
        match pending {
            Pending::SaveTo(n) => self.save_to(n),
            Pending::Write { slot, load } => self.write_import(slot, load),
            Pending::Delete(slot) => match self.saves.delete(slot) {
                Ok(()) => {
                    say!("save: deleted {slot}");
                    self.toasts
                        .write(ShowToast::info(format!("{slot} deleted.")));
                }
                Err(error) => {
                    say_err!("save: {slot} not deleted: {error}");
                    self.toasts.write(ShowToast::warning(format!(
                        "{slot} was not deleted: {error}"
                    )));
                }
            },
        }
    }

    /// A confirm modal, on the screen it was asked on.
    fn ask(&mut self, pending: Pending, title: String, body: String, confirm: &str) {
        let id = self
            .commands
            .spawn((
                DespawnOnExit(*self.state.get()),
                modal(
                    &self.fonts,
                    ModalSpec {
                        title,
                        body,
                        confirm: confirm.to_owned(),
                        cancel: Some("Keep it".to_owned()),
                    },
                ),
            ))
            .id();
        self.asked.0 = Some((id, pending));
    }

    fn open_game_export(&mut self) {
        let Some(session) = self
            .session
            .as_mut()
            .filter(|session| session.phase() != Phase::NoGuild)
        else {
            self.toasts
                .write(ShowToast::warning("There is no game to export."));
            return;
        };
        let bytes = session.encode(now_unix(), Style::Compact);
        self.open_export("This game".to_owned(), &bytes);
    }

    /// `[SAVE-030]` The bytes as one line, whether or not they load (`[SAVE-070]`).
    fn open_export(&mut self, what: String, bytes: &[u8]) {
        let guild = idle_sim::save::peek(bytes)
            .map(|info| info.summary.guild_name)
            .unwrap_or_default();
        self.transfer.panel = Panel::Export(Export {
            what,
            file_name: files::file_name(&guild, now_unix()),
            guild,
            text: idle_sim::save::export_bytes(bytes),
            status: None,
        });
    }

    /// The game in memory to manual slot `n`, pretty-printed (spec 11 §3.1), between ticks.
    fn save_to(&mut self, n: u8) {
        let slot = SaveSlot::Manual(n);
        let Some(session) = self
            .session
            .as_mut()
            .filter(|session| session.phase() != Phase::NoGuild)
        else {
            return;
        };
        let bytes = session.encode(now_unix(), Style::Pretty);
        match self.saves.write(slot, &bytes) {
            Ok(()) => {
                say!("save: saved to {slot}");
                self.toasts
                    .write(ShowToast::info(format!("Saved to {slot}.")));
            }
            Err(error) => {
                say_err!("save: {slot} not written: {error}");
                self.toasts.write(ShowToast::warning(format!(
                    "{slot} was not written: {error}"
                )));
            }
        }
    }

    /// `[SAVE-030]` `[SAVE-031]` `[SAVE-003]` Spec 11 §3.4 steps 1–5: the text read, migrated and
    /// reconciled into a preview, or refused with its typed error. Nothing is written.
    fn read_text(&mut self, text: &str) {
        let Some(content) = self.content.as_ref().map(|content| content.0.clone()) else {
            return;
        };
        let Panel::Import(import) = &mut self.transfer.panel else {
            return;
        };
        import.waiting = false;
        import.status = None;
        import.read = Some(match idle_sim::save::import(content, text) {
            Ok(imported) => {
                let preview = imported.preview();
                say!(
                    "import: {:?}, format {:?}, {} warning(s)",
                    preview.summary.guild_name,
                    preview.migrated_from,
                    preview.warnings.len()
                );
                for warning in &preview.warnings {
                    say!("import: {warning:?}");
                }
                Ok(Ready {
                    bytes: imported.bytes,
                    preview,
                })
            }
            Err(error) => {
                say_err!("import refused: {error}");
                Err(format!("Cannot import: {error}."))
            }
        });
    }

    /// Spec 11 §3.4 step 6: the import to manual slot `n`, then opened if `load` (the main menu's).
    fn write_import(&mut self, n: u8, load: bool) {
        let Panel::Import(Import {
            read: Some(Ok(ready)),
            ..
        }) = &self.transfer.panel
        else {
            return;
        };
        let bytes = ready.bytes.clone();
        let slot = SaveSlot::Manual(n);
        match self.saves.write(slot, &bytes) {
            Ok(()) => {
                say!("import: written to {slot}");
                self.toasts
                    .write(ShowToast::info(format!("Imported to {slot}.")));
                self.transfer.panel = Panel::Closed;
                if load && *self.state.get() == AppState::MainMenu {
                    self.intents.write(Intent::Load(slot));
                }
            }
            Err(error) => {
                self.import_status(Status::bad(format!("{slot} was not written: {error}")));
            }
        }
    }

    fn import_status(&mut self, status: Option<Status>) {
        if let Panel::Import(import) = &mut self.transfer.panel {
            import.waiting = false;
            import.status = status;
        }
    }

    fn wait(&mut self) {
        if let Panel::Import(import) = &mut self.transfer.panel {
            import.waiting = true;
            import.status = None;
        }
    }
}

/// The panel, built anew when it or the slots change.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn build_panel(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    transfer: Res<Transfer>,
    saves: Res<Saves>,
    files: Res<Files>,
    state: Res<State<AppState>>,
    roots: Query<Entity, With<TransferRoot>>,
    buttons: Query<&SaveButton>,
    mut focus: ResMut<InputFocus>,
    mut built_at: Local<Option<u64>>,
) {
    if !transfer.is_changed() && *built_at == Some(saves.slots_changed) {
        return;
    }
    *built_at = Some(saves.slots_changed);
    let had = !roots.is_empty();
    let kept = focus.0.and_then(|at| buttons.get(at).ok().cloned());
    for root in &roots {
        commands.entity(root).despawn();
    }
    let (title, panel_state) = match &transfer.panel {
        Panel::Closed => {
            if had {
                focus.0 = None;
            }
            return;
        }
        Panel::Export(export) => ("Export a save", Shown::Export(export)),
        Panel::Import(import) => ("Import a save", Shown::Import(import)),
    };
    let root = commands
        .spawn((
            TransferRoot,
            TabGroup::modal(),
            GlobalZIndex(theme::Z_TRANSFER),
            BackgroundColor(theme::BACKDROP),
            Interaction::default(),
            FocusPolicy::Block,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    let frame = commands
        .spawn((
            ChildOf(root),
            Node {
                width: px(theme::MODAL_WIDTH + theme::CARD_WIDTH),
                max_width: percent(90),
                max_height: percent(90),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .id();
    let shell = commands
        .spawn((ChildOf(frame), TransferPanel, panel(&fonts, title, true)))
        .id();
    let body = commands
        .spawn((
            ChildOf(shell),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::SPACE_M),
                padding: UiRect::all(px(theme::SPACE_L)),
                ..default()
            },
        ))
        .id();
    let mut out = Out {
        commands: &mut commands,
        fonts: &fonts,
        body,
        built: Vec::new(),
    };
    match panel_state {
        Shown::Export(export) => out.export(export, &files),
        Shown::Import(import) => {
            out.import(import, &saves, &files, *state.get() == AppState::MainMenu);
        }
    }
    let first = out.built.first().map(|(_, e)| *e);
    let again = kept.and_then(|kept| out.built.iter().find(|(b, _)| *b == kept).map(|(_, e)| *e));
    focus.0 = again.or(first);
}

enum Shown<'a> {
    Export(&'a Export),
    Import(&'a Import),
}

/// Spawns a panel's lines and buttons into `body`.
struct Out<'a, 'w, 's> {
    commands: &'a mut Commands<'w, 's>,
    fonts: &'a UiFonts,
    body: Entity,
    built: Vec<(SaveButton, Entity)>,
}

impl Out<'_, '_, '_> {
    fn line(&mut self, text: impl Into<String>, size: f32, colour: Color) -> Entity {
        self.commands
            .spawn((
                ChildOf(self.body),
                theme::text(self.fonts, text, size, colour),
            ))
            .id()
    }

    fn status(&mut self, status: Option<&Status>) {
        if let Some(status) = status {
            let colour = if status.good {
                theme::UPSIDE
            } else {
                theme::DOWNSIDE
            };
            self.line(status.text.clone(), theme::FONT_BODY, colour);
        }
    }

    fn row(&mut self) -> Entity {
        self.commands.spawn((ChildOf(self.body), wrap_row())).id()
    }

    fn button(
        &mut self,
        parent: Entity,
        text: impl Into<String>,
        pressed: SaveButton,
        picked: bool,
        enabled: bool,
    ) {
        let mut entity =
            self.commands
                .spawn((ChildOf(parent), button(self.fonts, text), pressed.clone()));
        if picked {
            entity.insert(UiButton::picked());
        }
        if !enabled {
            entity.insert(Disabled);
        }
        let id = entity.id();
        self.built.push((pressed, id));
    }

    fn export(&mut self, export: &Export, files: &Files) {
        let guild = if export.guild.is_empty() {
            "no guild named"
        } else {
            export.guild.as_str()
        };
        self.line(
            format!(
                "{}: {guild}. One line of {} characters, to keep or to import on another machine.",
                export.what,
                export.text.chars().count()
            ),
            theme::FONT_BODY,
            theme::TEXT,
        );
        let shown: String = export.text.chars().take(SHOWN_CHARS).collect();
        let frame = self
            .commands
            .spawn((
                ChildOf(self.body),
                Node {
                    padding: UiRect::all(px(theme::SPACE_M)),
                    border: UiRect::all(px(theme::BORDER_WIDTH)),
                    ..default()
                },
                BackgroundColor(theme::SLOT),
                BorderColor::all(theme::BORDER),
                // The tooltip's frame in Native (issue #37, `[PRES-129]`).
                NativeSkin(Skin::Tooltip),
            ))
            .id();
        self.commands.spawn((
            ChildOf(frame),
            theme::text(
                self.fonts,
                format!("{shown}…"),
                theme::FONT_SMALL,
                theme::TEXT_DIM,
            ),
        ));
        let row = self.row();
        self.button(row, "Copy", SaveButton::Copy, false, true);
        let (label, can) = match files {
            Files::Page => ("Download", true),
            Files::Unavailable(_) => ("Save as a file", false),
            _ => ("Save as a file", true),
        };
        self.button(row, label, SaveButton::Download, false, can);
        match files {
            Files::Unavailable(why) => {
                self.line(
                    format!("No file can be saved here: {why}."),
                    theme::FONT_SMALL,
                    theme::TEXT_DIM,
                );
            }
            _ => {
                if let Some(place) = files.place() {
                    self.line(
                        format!("Files go to {place} as {}.", export.file_name),
                        theme::FONT_SMALL,
                        theme::TEXT_DIM,
                    );
                }
            }
        }
        self.status(export.status.as_ref());
    }

    fn import(&mut self, import: &Import, saves: &Saves, files: &Files, in_menu: bool) {
        self.line(
            "Paste an export (Paste, or Ctrl+V), or open an export file. Nothing is written until \
             you pick a slot and confirm.",
            theme::FONT_BODY,
            theme::TEXT,
        );
        let row = self.row();
        self.button(row, "Paste", SaveButton::Paste, false, true);
        let can_open = !matches!(files, Files::Unavailable(_));
        self.button(row, "Open a file", SaveButton::FromFile, false, can_open);
        if let Some(names) = &import.files
            && !names.is_empty()
        {
            if let Some(place) = files.place() {
                self.line(
                    format!("Export files in {place}, newest first:"),
                    theme::FONT_SMALL,
                    theme::TEXT_DIM,
                );
            }
            let row = self.row();
            for name in names.iter().take(FILES_SHOWN) {
                self.button(
                    row,
                    name.clone(),
                    SaveButton::OpenFile(name.clone()),
                    false,
                    true,
                );
            }
        }
        if import.waiting {
            self.line(
                "Waiting for the browser…",
                theme::FONT_BODY,
                theme::TEXT_DIM,
            );
        }
        self.status(import.status.as_ref());
        match &import.read {
            None => {}
            Some(Err(why)) => {
                let line = self.line(why.clone(), theme::FONT_BODY, theme::DOWNSIDE);
                self.commands.entity(line).insert(ImportVerdict);
            }
            Some(Ok(ready)) => self.preview(import, ready, saves, in_menu),
        }
    }

    /// Spec 11 §3.4 step 5: guild, level, heroes, last seen, warnings, and the slot it goes to.
    fn preview(&mut self, import: &Import, ready: &Ready, saves: &Saves, in_menu: bool) {
        let preview = &ready.preview;
        let summary = &preview.summary;
        let guild = if summary.guild_name.is_empty() {
            "A save with no guild yet"
        } else {
            summary.guild_name.as_str()
        };
        let heroes = summary.hero_count;
        let line = self.line(
            format!(
                "{guild}: guild level {}, {heroes} {}.",
                summary.guild_level,
                if heroes == 1 { "hero" } else { "heroes" }
            ),
            theme::FONT_HEADING,
            theme::TEXT_TITLE,
        );
        self.commands.entity(line).insert(ImportVerdict);
        let mut said = format!(
            "Played {}, saved {}.",
            played(summary.playtime_ticks),
            ago(now_unix().saturating_sub(preview.last_seen_unix))
        );
        if summary.in_run {
            said.push_str(" In a run.");
        }
        self.line(said, theme::FONT_BODY, theme::TEXT);
        if let Some(from) = preview.migrated_from {
            self.line(
                format!("Saved by an older version (format {from}), and brought up to date."),
                theme::FONT_BODY,
                theme::TEXT_DIM,
            );
        }
        let n = preview.warnings.len();
        if n > 0 {
            self.line(
                format!(
                    "{n} {} in the save no longer {} the game's content and will change to fit.",
                    if n == 1 { "thing" } else { "things" },
                    if n == 1 { "matches" } else { "match" },
                ),
                theme::FONT_BODY,
                theme::DOWNSIDE,
            );
        }
        let slots = saves.list();
        let now = now_unix();
        self.line("Save it to:", theme::FONT_BODY, theme::TEXT_DIM);
        let row = self.row();
        for n in 0..MANUAL_SLOTS {
            let slot = SaveSlot::Manual(n);
            let held = slots.iter().find(|info| info.slot == slot);
            self.button(
                row,
                format!("{slot}: {}", slot_line(held, now)),
                SaveButton::Target(n),
                import.target == n,
                true,
            );
        }
        let slot = SaveSlot::Manual(import.target);
        let row = self.row();
        self.button(
            row,
            format!("Save to {slot}"),
            SaveButton::Write { load: false },
            false,
            true,
        );
        if in_menu {
            self.button(
                row,
                format!("Save to {slot} and play"),
                SaveButton::Write { load: true },
                false,
                true,
            );
        }
    }
}
