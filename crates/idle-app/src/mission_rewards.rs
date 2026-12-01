//! The mission reward pop-up (spec 10 §3.7 Mission rewards, issue #62, `[PRES-137]`): each Collect's
//! `MissionFinished` (`[GUILD-051]`) opens a mobile-game style reward screen over the hub.
//!
//! - **Model** ([`reward_screen`], pure): the outcome title, the mission's name and icon, and one
//!   [`RewardTile`] per reward in the event's order: gold, XP per hero in mission order, each bank
//!   item, the recruit. Every number is from the event or a snapshot view (`[PRES-050]`); a zero gold
//!   or XP amount, an item no longer in the inventory and a recruit no longer queued are left out.
//! - **Queue** ([`RewardQueue`]): [`queue_rewards`] reads the `MissionFinished` events the dispatch
//!   releases, in any state with a game, and keeps their screens in order. The front one is shown
//!   while the hub is up; when it closes, the next opens, so several Collects show one after another.
//! - **Look**: a dark backdrop at the modal layer, a [`Modal`] in the [`crate::ui::ModalStack`] (focus
//!   trapped, `Esc` closes, `[PRES-062]`); centred, the mission small, the outcome title large, a soft
//!   glow drawn at startup ([`glow_pixels`], the same on every renderer) behind a wrap row of tiles at
//!   [`theme::REWARD_TILE`], each with its label and its tooltip (`[PRES-063]`). The tiles pop in one
//!   after another ([`tile_scale`]); a press on the backdrop or on Collect before they are all in
//!   shows them all, and Collect then closes the pop-up.
//!
//! Tags: PRES-137, PRES-050, PRES-061, PRES-062, PRES-063.

use std::collections::VecDeque;

use bevy::asset::RenderAssetUsages;
use bevy::input_focus::tab_navigation::{TabGroup, TabIndex};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::ui::FocusPolicy;
use idle_content::ContentDb;
use idle_content::id::{MissionDefId, kind};
use idle_content::progression::Quality;
use idle_render::IconRef;
use idle_sim::EventKind;
use idle_sim::events::{MissionOutcome, MissionXp};
use idle_sim::snapshot::Snapshot;
use idle_sim::state::{HeroId, ItemInstanceId};

use crate::choice_ui::name_of;
use crate::hall::model::{race_portrait, spec_icon};
use crate::player::Dispatch;
use crate::player::describe::{money, money_coins};
use crate::session::{Content, Session};
use crate::sheet::model::Roster;
use crate::states::AppState;
use crate::tooltips::{item_icon, item_tooltip};
use crate::ui::{
    Modal, ModalAnswer, PortraitSource, TipIcon, TipLine, TipTone, Tooltip, UiEvent, UiFonts,
    big_button, coins, item_slot, portrait, theme,
};

/// The coin icon the gold tile shows.
pub const GOLD_ICON: &str = "INV_Misc_Coin_02";

/// The fields of one `MissionFinished`, as the pop-up reads them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissionFinishedData {
    /// The mission def's content id.
    pub def: String,
    pub outcome: MissionOutcome,
    pub xp: Vec<MissionXp>,
    pub gold_copper: u64,
    pub items: Vec<ItemInstanceId>,
    pub recruit: Option<HeroId>,
}

impl MissionFinishedData {
    /// The event's fields, if it is a `MissionFinished`.
    pub fn of(event: &EventKind) -> Option<Self> {
        match event {
            EventKind::MissionFinished {
                def,
                outcome,
                xp,
                gold_copper,
                items,
                recruit,
                ..
            } => Some(Self {
                def: def.clone(),
                outcome: *outcome,
                xp: xp.clone(),
                gold_copper: *gold_copper,
                items: items.clone(),
                recruit: *recruit,
            }),
            _ => None,
        }
    }
}

/// What a tile stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RewardKind {
    /// The copper paid.
    Gold(u64),
    /// A hero's XP.
    Xp(HeroId),
    /// A bank item.
    Item(ItemInstanceId),
    /// A queued recruit.
    Recruit(HeroId),
}

/// One reward on the pop-up: its picture, its label under it and its tooltip.
#[derive(Clone, Debug, PartialEq)]
pub struct RewardTile {
    pub kind: RewardKind,
    pub picture: Option<PortraitSource>,
    /// An item's quality, or the quality a recruit's rarity shares, for the slot's edge.
    pub quality: Option<Quality>,
    /// A recruit's spec icon, under the picture.
    pub spec_icon: Option<IconRef>,
    /// A stack's count, shown in the corner when over 1.
    pub count: u32,
    pub label: String,
    pub label_colour: Color,
    /// A gold "Level N!" over the picture.
    pub badge: Option<String>,
    pub tip: Vec<TipLine>,
    pub tip_icon: Option<IconRef>,
}

/// The whole pop-up for one Collect.
#[derive(Clone, Debug, PartialEq)]
pub struct RewardScreen {
    pub title: String,
    pub title_colour: Color,
    /// A failure's line under the title.
    pub subtitle: Option<String>,
    pub outcome: MissionOutcome,
    pub mission_name: String,
    pub mission_icon: String,
    pub tiles: Vec<RewardTile>,
}

/// The title and its colour for an outcome.
fn title(outcome: MissionOutcome) -> (&'static str, Color, Option<&'static str>) {
    match outcome {
        MissionOutcome::Success => ("Mission Complete!", theme::TEXT_TITLE, None),
        MissionOutcome::Critical => ("Critical Success!", theme::PARTY_GOLD, None),
        MissionOutcome::Failed => (
            "Mission Failed",
            theme::DOWNSIDE,
            Some("Your heroes came back with less."),
        ),
    }
}

/// `[PRES-137]` The pop-up for `finished`, from the snapshot taken after the Collect.
pub fn reward_screen(
    db: &ContentDb,
    snapshot: &Snapshot,
    finished: &MissionFinishedData,
) -> RewardScreen {
    let def = MissionDefId::new(&finished.def)
        .ok()
        .and_then(|id| db.by_id(&id));
    let (title, title_colour, subtitle) = title(finished.outcome);
    let mut tiles = Vec::new();

    if finished.gold_copper > 0 {
        let words = money(finished.gold_copper);
        tiles.push(RewardTile {
            kind: RewardKind::Gold(finished.gold_copper),
            picture: Some(PortraitSource::Icon(IconRef(GOLD_ICON.to_owned()))),
            quality: None,
            spec_icon: None,
            count: 1,
            label: words.clone(),
            label_colour: theme::TEXT_MONEY,
            badge: None,
            tip: vec![TipLine::new(
                format!("{words} added to the guild's gold"),
                TipTone::Money,
            )],
            tip_icon: Some(IconRef(GOLD_ICON.to_owned())),
        });
    }

    for gain in finished.xp.iter().filter(|x| x.amount > 0) {
        let Some(hero) = snapshot.roster.iter().find(|h| h.id == gain.hero) else {
            continue;
        };
        let crest = PortraitSource::Class {
            class: hero.class.clone(),
            race: hero.race.clone(),
        };
        let level = gain.levels.last().copied();
        let mut tip = vec![TipLine::new(
            format!("{}: +{} XP", hero.name, gain.amount),
            TipTone::Title(theme::rarity_colour(hero.rarity)),
        )];
        if let Some(level) = level {
            tip.push(TipLine::new(
                format!("Reached level {level}"),
                TipTone::Good,
            ));
        }
        tiles.push(RewardTile {
            kind: RewardKind::Xp(hero.id),
            picture: Some(race_portrait(db, hero).map_or(crest, PortraitSource::Art)),
            quality: None,
            spec_icon: None,
            count: 1,
            label: format!("+{} XP", gain.amount),
            label_colour: theme::TEXT,
            badge: level.map(|l| format!("Level {l}!")),
            tip,
            tip_icon: None,
        });
    }

    let names = Roster {
        heroes: &snapshot.roster,
    };
    for id in &finished.items {
        let Some(item) = snapshot.inventory.items.iter().find(|i| i.id == *id) else {
            continue;
        };
        let quality = item.quality.unwrap_or(Quality::Common);
        tiles.push(RewardTile {
            kind: RewardKind::Item(*id),
            picture: item_icon(item).map(PortraitSource::Icon),
            quality: item.quality,
            spec_icon: None,
            count: u32::from(item.count),
            label: item.name.clone().unwrap_or_else(|| item.item.clone()),
            label_colour: theme::quality_colour(quality),
            badge: None,
            tip: item_tooltip(item, &names),
            tip_icon: item_icon(item),
        });
    }

    if let Some(recruit) = finished.recruit
        && let Some(candidate) = snapshot
            .guild
            .as_ref()
            .and_then(|g| g.pending_invites.iter().find(|c| c.hero.id == recruit))
    {
        let hero = &candidate.hero;
        let crest = PortraitSource::Class {
            class: hero.class.clone(),
            race: hero.race.clone(),
        };
        let race = name_of::<kind::Race>(db, &hero.race, |d| d.name.clone());
        let spec = name_of::<kind::Spec>(db, &hero.spec, |d| d.name.clone());
        let class = name_of::<kind::Class>(db, &hero.class, |d| d.name.clone());
        let colour = theme::rarity_colour(hero.rarity);
        let rarity = theme::rarity_label(hero.rarity);
        tiles.push(RewardTile {
            kind: RewardKind::Recruit(hero.id),
            picture: Some(race_portrait(db, hero).map_or(crest, PortraitSource::Art)),
            quality: Some(theme::rarity_quality(hero.rarity)),
            spec_icon: spec_icon(db, hero),
            count: 1,
            label: "New recruit".to_owned(),
            label_colour: colour,
            badge: None,
            tip: vec![
                TipLine::new(hero.name.clone(), TipTone::Title(colour)),
                TipLine::new(
                    format!("Level {} {race} {spec} {class}", hero.level),
                    TipTone::Body,
                ),
                TipLine::new(format!("{rarity} recruit"), TipTone::Tinted(colour)),
                TipLine::new("Waiting in Recruits", TipTone::Dim),
            ],
            tip_icon: None,
        });
    }

    RewardScreen {
        title: title.to_owned(),
        title_colour,
        subtitle: subtitle.map(str::to_owned),
        outcome: finished.outcome,
        mission_name: def.map_or_else(|| finished.def.clone(), |d| d.name.clone()),
        mission_icon: def.map(|d| d.icon.clone()).unwrap_or_default(),
        tiles,
    }
}

/// When tile `index` starts to pop, in seconds after the pop-up opens.
fn tile_start(index: usize) -> f32 {
    index as f32 * theme::REWARD_POP_GAP
}

/// `[PRES-137]` Tile `index`'s scale `seconds` after the pop-up opened: 0 before its start, easing
/// out up to [`theme::REWARD_POP_PEAK`], then back to 1, over [`theme::REWARD_POP_SECS`].
pub fn tile_scale(seconds: f32, index: usize) -> f32 {
    let t = (seconds - tile_start(index)) / theme::REWARD_POP_SECS;
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let rise = theme::REWARD_POP_RISE;
    if t < rise {
        let u = t / rise;
        theme::REWARD_POP_PEAK * (1.0 - (1.0 - u).powi(3))
    } else {
        let u = (t - rise) / (1.0 - rise);
        let eased = u * u * (3.0 - 2.0 * u);
        theme::REWARD_POP_PEAK + (1.0 - theme::REWARD_POP_PEAK) * eased
    }
}

/// How long after opening every one of `tiles` tiles is in.
pub fn all_in_after(tiles: usize) -> f32 {
    tiles.checked_sub(1).map_or(0.0, tile_start) + theme::REWARD_POP_SECS
}

/// The screens waiting to be shown, the shown one first, and the pop-up showing it.
#[derive(Resource, Debug, Default)]
pub struct RewardQueue {
    pub screens: VecDeque<RewardScreen>,
    open: Option<Entity>,
}

/// The pop-up's root: how long it has been open, in seconds.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct RewardPopup {
    pub seconds: f32,
    pub tiles: usize,
}

/// A tile, by its place on the pop-up: the node that pops in.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RewardTileNode(pub usize);

/// A tile's picture, carrying its tooltip.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RewardTilePicture(pub usize);

/// The Collect button that closes the pop-up.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RewardCollect;

/// The glow behind the tiles, drawn once at startup.
#[derive(Resource, Clone, Debug)]
pub struct RewardGlowImage(pub Handle<Image>);

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<RewardQueue>()
        .add_systems(Startup, make_glow)
        .add_systems(
            Update,
            (show_rewards, read_rewards, pop_tiles)
                .chain()
                .run_if(in_state(AppState::Hub)),
        );
}

/// The glow's RGBA pixels, `side` square: [`theme::REWARD_GLOW`] at the centre, fading with the
/// square of the distance to nothing at the edge of the circle.
pub fn glow_pixels(side: u32) -> Vec<u8> {
    let glow = theme::REWARD_GLOW.to_srgba();
    let half = side as f32 / 2.0;
    let mut out = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let dx = (x as f32 + 0.5 - half) / half;
            let dy = (y as f32 + 0.5 - half) / half;
            let fall = (1.0 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
            let alpha = glow.alpha * fall * fall;
            for channel in [glow.red, glow.green, glow.blue, alpha] {
                out.push((channel.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
        }
    }
    out
}

fn make_glow(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let side = theme::REWARD_GLOW_TEXELS;
    let image = Image::new(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        glow_pixels(side),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    );
    commands.insert_resource(RewardGlowImage(images.add(image)));
}

/// `[PRES-137]` Queues a reward screen for each mission collected this frame, in any state with a
/// game.
pub(crate) fn queue_rewards(
    dispatch: Res<Dispatch>,
    content: Res<Content>,
    mut session: ResMut<Session>,
    mut queue: ResMut<RewardQueue>,
) {
    let finished: Vec<MissionFinishedData> = dispatch
        .released()
        .iter()
        .filter_map(|event| MissionFinishedData::of(&event.kind))
        .collect();
    if finished.is_empty() {
        return;
    }
    let snapshot = session.view();
    for done in &finished {
        queue
            .screens
            .push_back(reward_screen(&content.0, snapshot, done));
    }
}

/// Drops the screen whose pop-up has closed, and opens the next one.
fn show_rewards(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    glow: Option<Res<RewardGlowImage>>,
    mut queue: ResMut<RewardQueue>,
    popups: Query<(), With<RewardPopup>>,
) {
    if let Some(open) = queue.open {
        if popups.contains(open) {
            return;
        }
        queue.open = None;
        queue.screens.pop_front();
    }
    let Some(screen) = queue.screens.front() else {
        return;
    };
    let root = spawn_popup(&mut commands, &fonts, glow.map(|g| g.0.clone()), screen);
    queue.open = Some(root);
}

/// Builds the pop-up over the whole screen and hands back its root.
pub fn spawn_popup(
    commands: &mut Commands,
    fonts: &UiFonts,
    glow: Option<Handle<Image>>,
    screen: &RewardScreen,
) -> Entity {
    let root = commands
        .spawn((
            RewardPopup {
                seconds: 0.0,
                tiles: screen.tiles.len(),
            },
            Modal::default(),
            TabGroup::modal(),
            DespawnOnExit(AppState::Hub),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: px(theme::SPACE_L),
                ..default()
            },
            BackgroundColor(theme::REWARD_BACKDROP),
            FocusPolicy::Block,
            Interaction::default(),
            GlobalZIndex(theme::Z_MODAL),
        ))
        .id();

    // The mission, small, at the top.
    let head = commands
        .spawn((
            ChildOf(root),
            Node {
                align_items: AlignItems::Center,
                column_gap: px(theme::SPACE_M),
                ..default()
            },
        ))
        .id();
    if !screen.mission_icon.is_empty() {
        commands
            .spawn((
                ChildOf(head),
                item_slot(
                    Some(PortraitSource::Icon(IconRef(screen.mission_icon.clone()))),
                    None,
                    None,
                    theme::REWARD_MISSION_ICON,
                    false,
                ),
            ))
            .remove::<TabIndex>();
    }
    commands.spawn((
        ChildOf(head),
        theme::text(
            fonts,
            screen.mission_name.clone(),
            theme::FONT_HEADING,
            theme::TEXT,
        ),
    ));

    // The outcome, large.
    commands.spawn((
        ChildOf(root),
        theme::text(
            fonts,
            screen.title.clone(),
            theme::FONT_REWARD_TITLE,
            screen.title_colour,
        ),
    ));
    if let Some(line) = &screen.subtitle {
        commands.spawn((
            ChildOf(root),
            theme::text(fonts, line.clone(), theme::FONT_BODY, theme::TEXT_DIM),
        ));
    }

    // The tiles in a wrap row, over the glow.
    let stage = commands
        .spawn((
            ChildOf(root),
            Node {
                max_width: percent(80),
                margin: UiRect::vertical(px(theme::SPACE_XL)),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .id();
    if let Some(image) = glow {
        let reach = px(-theme::REWARD_GLOW_REACH);
        commands.spawn((
            ChildOf(stage),
            Node {
                position_type: PositionType::Absolute,
                left: reach,
                right: reach,
                top: reach,
                bottom: reach,
                ..default()
            },
            ImageNode::new(image),
            Pickable::IGNORE,
        ));
    }
    let row = commands
        .spawn((
            ChildOf(stage),
            Node {
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::Center,
                column_gap: px(theme::SPACE_L),
                row_gap: px(theme::SPACE_L),
                ..default()
            },
        ))
        .id();
    if screen.tiles.is_empty() {
        commands.spawn((
            ChildOf(row),
            theme::text(fonts, "No rewards", theme::FONT_BODY, theme::TEXT_DIM),
        ));
    }
    for (index, tile) in screen.tiles.iter().enumerate() {
        spawn_tile(commands, fonts, row, index, tile);
    }

    commands.spawn((ChildOf(root), big_button(fonts, "Collect"), RewardCollect));
    root
}

fn spawn_tile(
    commands: &mut Commands,
    fonts: &UiFonts,
    row: Entity,
    index: usize,
    tile: &RewardTile,
) {
    let at = commands
        .spawn((
            ChildOf(row),
            RewardTileNode(index),
            UiTransform::from_scale(Vec2::splat(0.0)),
            Node {
                width: px(theme::REWARD_TILE_WIDTH),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(theme::SPACE_S),
                ..default()
            },
        ))
        .id();
    let picture = commands
        .spawn((
            ChildOf(at),
            item_slot(
                tile.picture.clone(),
                None,
                tile.quality,
                theme::REWARD_TILE,
                false,
            ),
            RewardTilePicture(index),
            Tooltip(tile.tip.clone()),
        ))
        // After Collect, so the button has the focus when the pop-up opens.
        .insert(TabIndex(1))
        .id();
    if let Some(icon) = &tile.tip_icon {
        commands.entity(picture).insert(TipIcon(icon.clone()));
    }
    if let Some(icon) = &tile.spec_icon {
        commands.spawn((
            ChildOf(at),
            portrait(PortraitSource::Icon(icon.clone()), theme::ICON_SMALL),
            Pickable::IGNORE,
        ));
    }
    if let Some(badge) = &tile.badge {
        commands.spawn((
            ChildOf(picture),
            Node {
                position_type: PositionType::Absolute,
                top: px(-theme::SPACE_L),
                ..default()
            },
            ZIndex(3),
            Pickable::IGNORE,
            theme::text(fonts, badge.clone(), theme::FONT_HEADING, theme::PARTY_GOLD),
        ));
    }
    if tile.count > 1 {
        commands.spawn((
            ChildOf(picture),
            Node {
                position_type: PositionType::Absolute,
                right: px(theme::SPACE_S),
                bottom: px(0),
                ..default()
            },
            ZIndex(3),
            Pickable::IGNORE,
            theme::text(
                fonts,
                tile.count.to_string(),
                theme::FONT_HEADING,
                theme::TEXT,
            ),
        ));
    }
    match tile.kind {
        RewardKind::Gold(copper) => {
            commands.spawn((
                ChildOf(at),
                coins(fonts, &money_coins(copper), theme::FONT_BODY),
            ));
        }
        _ => {
            commands.spawn((
                ChildOf(at),
                theme::text(
                    fonts,
                    tile.label.clone(),
                    theme::FONT_BODY,
                    tile.label_colour,
                ),
                TextLayout::new_with_justify(Justify::Center),
            ));
        }
    }
}

/// A press on the backdrop, a tile or Collect before every tile is in shows them all; once they are,
/// Collect answers the modal, which closes it.
fn read_rewards(
    mut events: MessageReader<UiEvent>,
    mut popups: Query<(&mut RewardPopup, Ref<Interaction>)>,
    collects: Query<(), With<RewardCollect>>,
    tiles: Query<(), With<RewardTilePicture>>,
) {
    let pressed = events.read().any(|event| {
        matches!(event, UiEvent::Pressed(at) if collects.contains(*at) || tiles.contains(*at))
    });
    for (mut popup, interaction) in &mut popups {
        let backdrop = interaction.is_changed() && *interaction == Interaction::Pressed;
        if pressed || backdrop {
            popup.seconds = popup.seconds.max(all_in_after(popup.tiles));
        }
    }
}

/// Pops the tiles in, and arms Collect to close the pop-up once they are all in.
fn pop_tiles(
    mut commands: Commands,
    time: Res<Time>,
    mut popups: Query<&mut RewardPopup>,
    mut tiles: Query<(&RewardTileNode, &mut UiTransform)>,
    collects: Query<Entity, (With<RewardCollect>, Without<ModalAnswer>)>,
) {
    let Some(mut popup) = popups.iter_mut().next() else {
        return;
    };
    popup.seconds += time.delta_secs();
    for (tile, mut transform) in &mut tiles {
        // Never quite 0: a node scaled to nothing cannot be inverted for picking.
        let scale = tile_scale(popup.seconds, tile.0).max(0.01);
        if transform.scale != Vec2::splat(scale) {
            transform.scale = Vec2::splat(scale);
        }
    }
    if popup.seconds >= all_in_after(popup.tiles) {
        for button in &collects {
            commands.entity(button).insert(ModalAnswer(true));
        }
    }
}

#[cfg(test)]
mod tests {
    use idle_content::common::Rarity;
    use idle_sim::snapshot::{CandidateView, InventoryView, ItemView};

    use super::*;

    fn db() -> std::sync::Arc<ContentDb> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        std::sync::Arc::new(idle_content::load_dir(path).expect("the base pack"))
    }

    /// A one-hero guild's snapshot, and that hero's id.
    fn guild() -> (std::sync::Arc<ContentDb>, Snapshot, HeroId) {
        let db = db();
        let mut game = crate::session::Session::new(db.clone(), 3);
        game.apply(
            serde_json::from_str(
                r#"{ "CreateHero": {
                    "name": "Brakka", "race": "race:orc", "class": "class:warrior",
                    "spec": "spec:warrior.protection",
                    "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
                } }"#,
            )
            .expect("the command"),
        )
        .expect("hero");
        let snapshot = game.snapshot();
        let hero = snapshot.roster[0].id;
        (db, snapshot, hero)
    }

    fn item(id: u64, name: &str, quality: Quality) -> ItemView {
        ItemView {
            id: ItemInstanceId(id),
            item: format!("item:{id}"),
            name: Some(name.to_owned()),
            icon: Some("INV_Jewelry_Ring_01".to_owned()),
            quality: Some(quality),
            slot_kind: None,
            armor_type: None,
            weapon_type: None,
            raw: None,
            required_level: 1,
            item_level: 20,
            count: 1,
            sell_price_copper: 0,
            bound_to: None,
            holder: None,
            quarantined: false,
            upgrades: Vec::new(),
            contributions: Vec::new(),
            auras: Vec::new(),
            ability_book: None,
            merged: 0,
            rank: 0,
            rank_progress: (0, 0),
            copies_ready: 0,
            copy_of_worn: false,
        }
    }

    fn finished(outcome: MissionOutcome) -> MissionFinishedData {
        MissionFinishedData {
            def: "mission:bounty_board".to_owned(),
            outcome,
            xp: Vec::new(),
            gold_copper: 0,
            items: Vec::new(),
            recruit: None,
        }
    }

    fn kinds(screen: &RewardScreen) -> Vec<RewardKind> {
        screen.tiles.iter().map(|t| t.kind.clone()).collect()
    }

    // [PRES-137] Gold, then XP per hero, then items, in the event's order; zero gold and zero XP are
    // left out.
    #[test]
    fn tiles_follow_the_event_in_order() {
        let (db, mut snapshot, hero) = guild();
        snapshot.inventory = InventoryView {
            items: vec![
                item(7, "Elixir", Quality::Common),
                item(9, "Ring", Quality::Rare),
            ],
        };
        let mut done = finished(MissionOutcome::Success);
        done.gold_copper = 12_345;
        done.xp = vec![MissionXp {
            hero,
            amount: 250,
            levels: vec![2],
        }];
        done.items = vec![ItemInstanceId(9), ItemInstanceId(7)];
        let screen = reward_screen(&db, &snapshot, &done);
        assert_eq!(
            kinds(&screen),
            [
                RewardKind::Gold(12_345),
                RewardKind::Xp(hero),
                RewardKind::Item(ItemInstanceId(9)),
                RewardKind::Item(ItemInstanceId(7)),
            ]
        );
        assert_eq!(screen.mission_name, "Bounty Board");
        assert_eq!(screen.title, "Mission Complete!");
        let xp = &screen.tiles[1];
        assert_eq!(xp.label, "+250 XP");
        assert_eq!(xp.badge.as_deref(), Some("Level 2!"));
        assert_eq!(xp.tip[0].text, "Brakka: +250 XP");
        assert_eq!(xp.tip[1].text, "Reached level 2");
        assert_eq!(screen.tiles[2].tip[0].text, "Ring");
        assert_eq!(
            screen.tiles[0].tip[0].text,
            "1g 23s 45c added to the guild's gold"
        );

        done.gold_copper = 0;
        done.xp[0].amount = 0;
        let screen = reward_screen(&db, &snapshot, &done);
        assert_eq!(
            kinds(&screen),
            [
                RewardKind::Item(ItemInstanceId(9)),
                RewardKind::Item(ItemInstanceId(7)),
            ]
        );
    }

    // [PRES-137] A recruit's tile wears its rarity: the edge in the colour the rarity shares, the spec
    // icon under the portrait, the name and "<Rarity> recruit" in the rarity colour.
    #[test]
    fn recruit_tile_wears_its_rarity() {
        let (db, mut snapshot, _) = guild();
        let mut hero = snapshot.roster[0].clone();
        hero.id = HeroId(9_001);
        hero.name = "Zul".to_owned();
        hero.rarity = Rarity::Rare;
        snapshot
            .guild
            .as_mut()
            .expect("a guild")
            .pending_invites
            .push(CandidateView {
                hero: hero.clone(),
                source_run: None,
                mission: Some("Recruitment Drive".to_owned()),
                queued_tick: Default::default(),
            });
        let mut done = finished(MissionOutcome::Success);
        done.def = "mission:recruitment_drive".to_owned();
        done.recruit = Some(hero.id);
        let screen = reward_screen(&db, &snapshot, &done);
        assert_eq!(kinds(&screen), [RewardKind::Recruit(hero.id)]);
        let tile = &screen.tiles[0];
        let colour = theme::rarity_colour(Rarity::Rare);
        assert_eq!(tile.quality, Some(Quality::Rare));
        assert!(tile.spec_icon.is_some());
        assert_eq!(tile.spec_icon, spec_icon(&db, &hero));
        assert_eq!(tile.tip[0], TipLine::new("Zul", TipTone::Title(colour)));
        assert!(
            tile.tip
                .contains(&TipLine::new("Rare recruit", TipTone::Tinted(colour)))
        );
        assert_eq!(tile.label_colour, colour);
    }

    // [PRES-137] A failed mission brings back no items, and says so under its title.
    #[test]
    fn failed_mission_has_no_item_tiles() {
        let (db, snapshot, _) = guild();
        let mut done = finished(MissionOutcome::Failed);
        done.gold_copper = 50;
        let screen = reward_screen(&db, &snapshot, &done);
        assert_eq!(screen.title, "Mission Failed");
        assert_eq!(screen.title_colour, theme::DOWNSIDE);
        assert_eq!(
            screen.subtitle.as_deref(),
            Some("Your heroes came back with less.")
        );
        assert!(
            screen
                .tiles
                .iter()
                .all(|t| !matches!(t.kind, RewardKind::Item(_)))
        );
    }

    // [PRES-137] A critical success is titled so, in gold.
    #[test]
    fn critical_title() {
        let (db, snapshot, _) = guild();
        let screen = reward_screen(&db, &snapshot, &finished(MissionOutcome::Critical));
        assert_eq!(screen.title, "Critical Success!");
        assert_eq!(screen.title_colour, theme::PARTY_GOLD);
        assert_eq!(screen.subtitle, None);
    }

    // [PRES-137] An item id no longer in the inventory (sold the same frame) is left out.
    #[test]
    fn unknown_item_id_is_left_out() {
        let (db, snapshot, _) = guild();
        let mut done = finished(MissionOutcome::Success);
        done.items = vec![ItemInstanceId(424_242)];
        assert!(reward_screen(&db, &snapshot, &done).tiles.is_empty());
    }

    // [PRES-137] Each tile pops in after the one before: nothing before its start, over 1 at its
    // peak, 1 once settled.
    #[test]
    fn tiles_pop_in_one_after_another() {
        let peak_at = theme::REWARD_POP_RISE * theme::REWARD_POP_SECS;
        assert_eq!(tile_scale(0.0, 0), 0.0);
        assert!(tile_scale(peak_at, 0) > 1.0);
        assert_eq!(tile_scale(theme::REWARD_POP_SECS, 0), 1.0);
        let second = theme::REWARD_POP_GAP;
        assert_eq!(tile_scale(second, 1), 0.0, "the second waits its turn");
        assert!(tile_scale(second + peak_at, 1) > 1.0);
        assert_eq!(tile_scale(second + theme::REWARD_POP_SECS, 1), 1.0);
        assert!(tile_scale(peak_at, 0) <= theme::REWARD_POP_PEAK + 1e-4);
        assert_eq!(
            all_in_after(3),
            2.0 * theme::REWARD_POP_GAP + theme::REWARD_POP_SECS
        );
    }

    // [PRES-137] The glow is brightest at the centre and clear at the corners.
    #[test]
    fn glow_fades_out_from_the_centre() {
        let side = 16;
        let pixels = glow_pixels(side);
        let alpha = |x: u32, y: u32| pixels[((y * side + x) * 4 + 3) as usize];
        assert_eq!(alpha(0, 0), 0);
        assert!(alpha(side / 2, side / 2) > alpha(side / 4, side / 2));
    }
}
