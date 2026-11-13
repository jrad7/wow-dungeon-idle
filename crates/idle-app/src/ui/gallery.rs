//! A page with every widget on it, for `examples/toolkit_gallery.rs` to show and `tests/toolkit.rs` to
//! measure, so they look at the same thing. It runs with no sim. Its strings are the page's own.

use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use idle_content::common::{Rarity, School};
use idle_content::progression::Quality;
use idle_render::IconRef;

use super::fonts::UiFonts;
use super::theme;
use super::{
    BarKind, CardSpec, Disabled, GoldEdge, ModalSpec, Part, PortraitSource, RollFace, ShowToast,
    TipCompare, TipIcon, TipLine, TipPanel, TipTone, Tooltip, UiButton, bar, big_button, button,
    cancel_box, card, card_footer, check_box, divider, edit_button, gold_edge, grid, icon_button,
    list, list_row, modal, panel, panel_body, portrait, roll_button, selectable_row, slot_frame,
    tabs, window, wrap_row,
};
use super::{bank_frame, bank_slot, item_slot};

/// The gallery's bank grid's width in cells (issue #27): four, so it fits its window at 1.5x.
const GALLERY_BANK_COLUMNS: usize = 4;

const CLASSES: [&str; 9] = [
    "class:warrior",
    "class:paladin",
    "class:hunter",
    "class:rogue",
    "class:priest",
    "class:shaman",
    "class:mage",
    "class:warlock",
    "class:druid",
];

/// Enough rows and cells to overflow on any screen, so both scroll.
const LIST_ROWS: u32 = 60;
const GRID_CELLS: u32 = 400;

/// The toolkit and its page.
#[derive(Clone, Copy, Debug, Default)]
pub struct GalleryPlugin {
    /// Opens a modal over the page.
    pub modal: bool,
}

impl Plugin for GalleryPlugin {
    fn build(&self, app: &mut App) {
        super::plugin(app);
        app.add_systems(Startup, spawn_page.after(super::toast::spawn_toast_stack));
        if self.modal {
            app.add_systems(Startup, open_modal);
        }
    }
}

fn column() -> impl Bundle {
    Node {
        flex_direction: FlexDirection::Column,
        flex_grow: 1.0,
        flex_basis: px(0),
        min_width: px(0),
        row_gap: px(theme::SPACE_M),
        ..default()
    }
}

fn open_modal(mut commands: Commands, fonts: Res<UiFonts>) {
    commands.spawn(modal(
        &fonts,
        ModalSpec {
            title: "Abandon this run?".to_owned(),
            body:
                "You keep XP and loot, and lose the clear chest, the clear bonuses and the invite."
                    .to_owned(),
            confirm: "Abandon".to_owned(),
            cancel: Some("Keep going".to_owned()),
        },
    ));
}

fn spawn_page(mut commands: Commands, fonts: Res<UiFonts>, mut toasts: MessageWriter<ShowToast>) {
    toasts.write(ShowToast::info("Saved."));
    toasts.write(ShowToast::warning("Autosave failed: the disk is full.").persistent());

    let fonts = fonts.as_ref();
    commands
        .spawn((
            TabGroup::default(),
            Node {
                width: percent(100),
                height: percent(100),
                column_gap: px(theme::SPACE_M),
                padding: UiRect::all(px(theme::SPACE_M)),
                ..default()
            },
            BackgroundColor(theme::SLOT),
        ))
        .with_children(|page| {
            page.spawn(column()).with_children(|left| {
                left.spawn(panel(fonts, "Buttons, tabs, bars", true))
                    .with_children(|panel| {
                        panel.spawn(panel_body()).with_children(|body| {
                            body.spawn(tabs(
                                fonts,
                                &["Guild", "Hero", "Bank", "Recruits", "History", "Settings"],
                                true,
                            ));
                            body.spawn(wrap_row()).with_children(|row| {
                                row.spawn(button(fonts, "Start"));
                                row.spawn((button(fonts, "Disabled"), Disabled));
                                row.spawn((
                                    icon_button(IconRef("INV_Sword_04".to_owned())),
                                    TipIcon(IconRef("INV_Sword_04".to_owned())),
                                    Tooltip(vec![
                                        TipLine::new(
                                            "Gallery Blade",
                                            TipTone::Title(theme::quality_colour(Quality::Rare)),
                                        ),
                                        TipLine::new("Rare", TipTone::Dim),
                                        TipLine::new("One-Hand, Sword", TipTone::Body),
                                        TipLine::new("+5 Strength", TipTone::Body),
                                        TipLine::new("Equip: +10 Attack Power", TipTone::Good),
                                        TipLine::new("Sells for 1s 20c", TipTone::Money),
                                    ]),
                                    // What two heroes wear, as the loot pop-up compares (issue #11).
                                    TipCompare(vec![
                                        gallery_worn("Aldric", "Worn Shortsword", "INV_Sword_04"),
                                        gallery_worn(
                                            "Brena",
                                            "Tarnished Dagger",
                                            "INV_Weapon_ShortBlade_01",
                                        ),
                                    ]),
                                ));
                                row.spawn(icon_button(IconRef("Spell_Fire_FlameBolt".to_owned())));
                            });
                            // The loot pop-up's answers (issue #12): Need picked, Greed greyed.
                            body.spawn(wrap_row()).with_children(|row| {
                                row.spawn(roll_button(fonts, RollFace::Need))
                                    .insert(UiButton::picked());
                                row.spawn((roll_button(fonts, RollFace::Greed), Disabled));
                                row.spawn(roll_button(fonts, RollFace::Pass));
                            });
                            for (kind, fraction, label) in [
                                (BarKind::Health, 0.8, "HP 800 / 1000"),
                                (BarKind::Mana, 0.55, "Mana 550 / 1000"),
                                (BarKind::Rage, 0.3, "Rage 30 / 100"),
                                (BarKind::Energy, 0.9, "Energy 90 / 100"),
                                (BarKind::Cast, 0.7, "Fireball"),
                                (BarKind::Xp, 0.15, "XP 15%"),
                            ] {
                                let label = (!label.is_empty()).then(|| label.to_owned());
                                body.spawn(bar(fonts, kind, fraction, label));
                            }
                        });
                    });
                left.spawn(panel(fonts, "Colours, with words", false))
                    .with_children(|panel| {
                        panel.spawn(panel_body()).with_children(|body| {
                            body.spawn(wrap_row()).with_children(|row| {
                                for quality in [
                                    Quality::Poor,
                                    Quality::Common,
                                    Quality::Uncommon,
                                    Quality::Rare,
                                    Quality::Epic,
                                ] {
                                    row.spawn(theme::text(
                                        fonts,
                                        theme::quality_label(quality),
                                        theme::FONT_BODY,
                                        theme::quality_colour(quality),
                                    ));
                                }
                            });
                            body.spawn(wrap_row()).with_children(|row| {
                                for class in CLASSES {
                                    row.spawn(theme::text(
                                        fonts,
                                        class.trim_start_matches("class:"),
                                        theme::FONT_SMALL,
                                        theme::class_colour(class),
                                    ));
                                }
                            });
                            body.spawn(wrap_row()).with_children(|row| {
                                for (school, name) in [
                                    (School::Physical, "Physical"),
                                    (School::Holy, "Holy"),
                                    (School::Fire, "Fire"),
                                    (School::Nature, "Nature"),
                                    (School::Frost, "Frost"),
                                    (School::Shadow, "Shadow"),
                                    (School::Arcane, "Arcane"),
                                ] {
                                    row.spawn(theme::text(
                                        fonts,
                                        name,
                                        theme::FONT_SMALL,
                                        theme::school_colour(school),
                                    ));
                                }
                            });
                        });
                    });
            });

            page.spawn(column()).with_children(|middle| {
                middle
                    .spawn(panel(fonts, "List", false))
                    .with_children(|panel| {
                        panel.spawn(panel_body()).with_children(|body| {
                            body.spawn(list()).with_children(|list| {
                                for row in 0..LIST_ROWS {
                                    list.spawn(list_row(fonts, format!("Row {}", row + 1)));
                                }
                            });
                        });
                    });
                middle
                    .spawn(panel(fonts, "Grid", false))
                    .with_children(|panel| {
                        panel.spawn(panel_body()).with_children(|body| {
                            body.spawn(grid()).with_children(|grid| {
                                for cell in 0..GRID_CELLS {
                                    let class = CLASSES[cell as usize % CLASSES.len()];
                                    grid.spawn(portrait(
                                        PortraitSource::Class {
                                            class: class.to_owned(),
                                            race: "race:human".to_owned(),
                                        },
                                        theme::ICON,
                                    ));
                                }
                            });
                        });
                    });
            });

            page.spawn(column()).with_children(|right| {
                right
                    .spawn(panel(fonts, "Card", false))
                    .with_children(|panel| {
                        panel.spawn(panel_body()).with_children(|body| {
                            body.spawn(card(
                                fonts,
                                CardSpec {
                                    image: Some(PortraitSource::Icon(IconRef(
                                        "INV_Sword_04".to_owned(),
                                    ))),
                                    title: format!("Boon ({})", theme::rarity_label(Rarity::Rare)),
                                    title_colour: theme::rarity_colour(Rarity::Rare),
                                    subtitle: "Pick one".to_owned(),
                                    body: "Your party deals more damage for the rest of the run."
                                        .to_owned(),
                                },
                            ))
                            .with_children(|card| {
                                card.spawn(card_footer()).with_children(|footer| {
                                    footer.spawn(button(fonts, "Take"));
                                    footer.spawn(button(fonts, "Skip"));
                                });
                            });
                        });
                    });
                // The hub's WoW pieces (issue #19): a window with its crest, check boxes (checked,
                // not, greyed), rows with portraits (the second picked) and the big button.
                right
                    .spawn(window(fonts, "Dungeons", Some(Part::CrestHorde)))
                    .with_children(|body| {
                        body.spawn(wrap_row()).with_children(|row| {
                            row.spawn(check_box(true));
                            row.spawn(theme::text(fonts, "Heroic", theme::FONT_SMALL, theme::TEXT));
                            row.spawn(check_box(false));
                            row.spawn(theme::text(fonts, "Hard", theme::FONT_SMALL, theme::TEXT));
                            row.spawn((check_box(false), Disabled));
                            // Issue #20: the cancel box, then the same picked.
                            row.spawn(cancel_box(fonts, "No modifier"));
                            row.spawn(cancel_box(fonts, "None"))
                                .insert(UiButton::picked());
                            // Issue #21: the edit button, and a picture in its slot frame.
                            row.spawn(edit_button(fonts, "Rename"));
                            row.spawn(slot_frame(
                                PortraitSource::Icon(IconRef("INV_Sword_04".to_owned())),
                                theme::ICON_SMALL + 2.0 * theme::SPACE_S,
                            ));
                            // Issue #26: item slots: an empty paper-doll slot, a worn one, the
                            // same picked, a bank icon with the upgrade arrow, and an empty bank
                            // cell; issue #27: edged Common (none), Uncommon, Rare and Epic.
                            let sword =
                                || Some(PortraitSource::Icon(IconRef("INV_Sword_04".to_owned())));
                            let side = theme::ITEM_SLOT;
                            row.spawn(item_slot(None, Some(Part::DollSlotHead), None, side, false));
                            row.spawn(item_slot(sword(), None, Some(Quality::Common), side, false));
                            row.spawn(item_slot(
                                sword(),
                                None,
                                Some(Quality::Uncommon),
                                side,
                                false,
                            ))
                            .insert(UiButton::picked());
                            row.spawn(item_slot(sword(), None, Some(Quality::Rare), side, true));
                            row.spawn(item_slot(sword(), None, Some(Quality::Epic), side, false));
                            row.spawn(item_slot(None, None, None, side, false));
                        });
                        // Issue #27: a bank grid, its cells touching in one frame: an Uncommon
                        // upgrade, a Rare, a Common, and an empty socket. Four across, so it fits
                        // the gallery's window at 1.5x; the Heroes tab's is seven.
                        body.spawn(bank_frame(GALLERY_BANK_COLUMNS as u16))
                            .with_children(|grid| {
                                let sword = || {
                                    Some(PortraitSource::Icon(IconRef("INV_Sword_04".to_owned())))
                                };
                                let side = theme::ITEM_SLOT;
                                grid.spawn(bank_slot(sword(), Some(Quality::Uncommon), side, true));
                                grid.spawn(bank_slot(sword(), Some(Quality::Rare), side, false));
                                grid.spawn(bank_slot(sword(), Some(Quality::Common), side, false));
                                for _ in 3..GALLERY_BANK_COLUMNS {
                                    grid.spawn(bank_slot(None, None, side, false));
                                }
                            });
                        // Issue #21: the client's divider between the row and the list.
                        body.spawn(divider());
                        body.spawn(list()).with_children(|list| {
                            for (index, (name, class)) in [
                                ("Ragefire Chasm", "class:warrior"),
                                ("Wailing Caverns", "class:druid"),
                                ("The Deadmines", "class:rogue"),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                let mut row = list.spawn(selectable_row(
                                    fonts,
                                    name,
                                    Some(PortraitSource::Class {
                                        class: class.to_owned(),
                                        race: "race:human".to_owned(),
                                    }),
                                ));
                                if index == 1 {
                                    row.insert(UiButton::picked());
                                }
                                // Issue #21: the gold edge marks the last row.
                                if index == 2 {
                                    row.with_children(|row| {
                                        row.spawn(gold_edge()).insert(GoldEdge(true));
                                    });
                                }
                            }
                        });
                        // At the left, clear of the toasts in the corner.
                        body.spawn(Node {
                            flex_shrink: 0.0,
                            ..default()
                        })
                        .with_children(|row| {
                            row.spawn(big_button(fonts, "Enter"));
                        });
                    });
            });
        });
}

/// A comparison panel for the gallery's tooltip: what a hero wears.
fn gallery_worn(hero: &str, item: &str, icon: &str) -> TipPanel {
    TipPanel {
        lines: vec![
            TipLine::new(format!("Currently equipped: {hero}"), TipTone::Dim),
            TipLine::new(item, TipTone::Title(theme::quality_colour(Quality::Common))),
            TipLine::new("One-Hand, Sword", TipTone::Body),
            TipLine::new("+2 Strength", TipTone::Body),
        ],
        icon: Some(IconRef(icon.to_owned())),
    }
}
