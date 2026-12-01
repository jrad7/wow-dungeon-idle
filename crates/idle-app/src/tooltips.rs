//! The three tooltip builders of spec 10 §3.8: `item_tooltip`, `aura_tooltip` and `ability_tooltip`,
//! with a trait's and a talent's built from the last two. Each turns a view, or content's display
//! data (ADR-0047), into [`TipLine`]s, and works nothing out (`[PRES-063]`, `[PRES-050]`): an item's
//! upgrades and who can wear it are the sim's (`ItemView`), an aura's modifier lines
//! are `snapshot::aura_lines`. No Bevy beyond a colour, so the tests need no app.
//!
//! The wording is ours, in the client's manner: name in its quality's colour, then what the thing is,
//! then what it does in green.
//!
//! Tags: PRES-063, PRES-061, PRES-050.

use idle_content::ContentDb;
use idle_content::abilities::{AbilityDef, AuraKind, AuraScope, Cost, Effect, Scaling, Who};
use idle_content::common::{Rarity, Resource, School};
use idle_content::id::kind;
use idle_content::progression::{
    ArmorType, RawWowStats, Slot, SlotKind, TalentDef, TalentGrant, WeaponType,
};
use idle_render::IconRef;
use idle_sim::snapshot::{AuraView, ItemAuraWhen, ItemView, aura_lines};
use idle_sim::state::{HeroId, Tick};

use crate::choice_ui::name_of;
use crate::player::describe::money;
use crate::ui::{TipLine, TipPanel, TipTone, theme};

/// A basis-point amount as a percentage: `250` is `2.5%`.
pub fn percent_bp(bp: i32) -> String {
    let sign = if bp < 0 { "-" } else { "" };
    let bp = bp.unsigned_abs();
    let (whole, part) = (bp / 100, bp % 100);
    if part == 0 {
        format!("{sign}{whole}%")
    } else {
        let part = format!("{part:02}");
        format!("{sign}{whole}.{}%", part.trim_end_matches('0'))
    }
}

/// Ticks (100 ms) as seconds: `25` is `2.5 s`.
pub fn seconds(ticks: u64) -> String {
    if ticks.is_multiple_of(10) {
        format!("{} s", ticks / 10)
    } else {
        format!("{}.{} s", ticks / 10, ticks % 10)
    }
}

/// An amount of a resource as the player reads it. The sim keeps Rage out of `tuning:combat.rage_max`
/// and Energy out of `energy_max` (1000 each, spec 04 §3.6), and a player reads both out of 100, as the
/// client does, so they are scaled to that (D10 of Phase 5); Mana is shown as the sim has it. A part of
/// a point shows as one decimal.
pub fn resource_amount(db: &ContentDb, resource: Option<Resource>, value: i64) -> String {
    let combat = &db.tuning().combat;
    let full = match resource {
        Some(Resource::Rage) => i64::from(combat.rage_max),
        Some(Resource::Energy) => i64::from(combat.energy_max),
        Some(Resource::Mana) | None => 0,
    };
    if full <= 0 {
        return value.to_string();
    }
    let tenths = value * 1000 / full;
    if tenths % 10 == 0 {
        (tenths / 10).to_string()
    } else {
        let sign = if tenths < 0 { "-" } else { "" };
        format!("{sign}{}.{}", (tenths / 10).abs(), (tenths % 10).abs())
    }
}

fn signed(value: i32) -> String {
    if value < 0 {
        value.to_string()
    } else {
        format!("+{value}")
    }
}

pub fn slot_kind_label(kind: SlotKind) -> &'static str {
    match kind {
        SlotKind::Head => "Head",
        SlotKind::Shoulder => "Shoulder",
        SlotKind::Chest => "Chest",
        SlotKind::Wrist => "Wrist",
        SlotKind::Hands => "Hands",
        SlotKind::Waist => "Waist",
        SlotKind::Legs => "Legs",
        SlotKind::Feet => "Feet",
        SlotKind::Neck => "Neck",
        SlotKind::Back => "Back",
        SlotKind::Finger => "Finger",
        SlotKind::Trinket => "Trinket",
        SlotKind::OneHand => "One-Hand",
        SlotKind::MainHandOnly => "Main Hand",
        SlotKind::TwoHand => "Two-Hand",
        SlotKind::OffHand => "Off Hand",
        SlotKind::Ranged => "Ranged",
    }
}

/// `None` for an item that is not armour.
fn armor_label(armor: ArmorType) -> Option<&'static str> {
    match armor {
        ArmorType::None => None,
        ArmorType::Cloth => Some("Cloth"),
        ArmorType::Leather => Some("Leather"),
        ArmorType::Mail => Some("Mail"),
        ArmorType::Plate => Some("Plate"),
        ArmorType::Shield => Some("Shield"),
    }
}

fn weapon_label(weapon: WeaponType) -> &'static str {
    match weapon {
        WeaponType::Axe | WeaponType::Axe2H => "Axe",
        WeaponType::Bow => "Bow",
        WeaponType::Gun => "Gun",
        WeaponType::Mace | WeaponType::Mace2H => "Mace",
        WeaponType::Polearm => "Polearm",
        WeaponType::Sword | WeaponType::Sword2H => "Sword",
        WeaponType::Staff => "Staff",
        WeaponType::Fist => "Fist Weapon",
        WeaponType::Dagger => "Dagger",
        WeaponType::Thrown => "Thrown",
        WeaponType::Crossbow => "Crossbow",
        WeaponType::Wand => "Wand",
        WeaponType::Misc => "Miscellaneous",
    }
}

pub fn resource_label(resource: Resource) -> &'static str {
    match resource {
        Resource::Mana => "Mana",
        Resource::Rage => "Rage",
        Resource::Energy => "Energy",
    }
}

fn school_label(school: School) -> &'static str {
    match school {
        School::Physical => "Physical",
        School::Holy => "Holy",
        School::Fire => "Fire",
        School::Nature => "Nature",
        School::Frost => "Frost",
        School::Shadow => "Shadow",
        School::Arcane => "Arcane",
    }
}

/// The item's own WoW stats, a line each, as the client words them.
fn raw_lines(raw: &RawWowStats) -> Vec<TipLine> {
    let mut lines = Vec::new();
    if raw.dps_x100 > 0 {
        lines.push(TipLine::new(
            format!(
                "{}.{:02} damage per second",
                raw.dps_x100 / 100,
                raw.dps_x100 % 100
            ),
            TipTone::Body,
        ));
    }
    if raw.speed_ms > 0 {
        lines.push(TipLine::new(
            format!(
                "Speed {}.{:02}",
                raw.speed_ms / 1000,
                raw.speed_ms % 1000 / 10
            ),
            TipTone::Body,
        ));
    }
    if raw.armor != 0 {
        lines.push(TipLine::new(format!("{} Armor", raw.armor), TipTone::Body));
    }
    for (value, name) in [
        (raw.str, "Strength"),
        (raw.agi, "Agility"),
        (raw.sta, "Stamina"),
        (raw.intellect, "Intellect"),
        (raw.spirit, "Spirit"),
    ] {
        if value != 0 {
            lines.push(TipLine::new(
                format!("{} {name}", signed(value)),
                TipTone::Body,
            ));
        }
    }
    for (value, what) in [
        (
            raw.spell_power,
            "Increases damage and healing done by spells by up to",
        ),
        (raw.healing, "Increases healing done by spells by up to"),
    ] {
        if value != 0 {
            lines.push(TipLine::new(
                format!("Equip: {what} {value}."),
                TipTone::Good,
            ));
        }
    }
    for (bp, what) in [
        (
            raw.crit_bp,
            "Improves your chance to get a critical strike by",
        ),
        (raw.haste_bp, "Increases your attack and casting speed by"),
    ] {
        if bp != 0 {
            lines.push(TipLine::new(
                format!("Equip: {what} {}.", percent_bp(bp)),
                TipTone::Good,
            ));
        }
    }
    for (value, what) in [(raw.mp5, "mana"), (raw.hp5, "health")] {
        if value != 0 {
            lines.push(TipLine::new(
                format!("Equip: Restores {value} {what} per 5 sec."),
                TipTone::Good,
            ));
        }
    }
    lines
}

/// The icon an item's tooltip shows top-left (issue #9, `[PRES-063]`): content's icon name from the
/// view, or `None` for a quarantined item or one without an icon.
pub fn item_icon(item: &ItemView) -> Option<IconRef> {
    if item.quarantined {
        return None;
    }
    item.icon
        .as_ref()
        .filter(|name| !name.is_empty())
        .map(|name| IconRef(name.clone()))
}

/// What the item tooltip knows of the heroes it names: a name, for its upgrade lines.
pub trait HeroNames {
    fn name(&self, hero: HeroId) -> String;
}

/// `item_tooltip` (spec 10 §3.8, `[PRES-063]`): name in its quality's colour and the quality in words,
/// slot and type, armour or damage and speed, the raw stats, the item's auras, required level,
/// upgrades, binding and sell price. What the stats convert to for each hero stays in `ItemView`, not
/// here (issue #9). A quarantined item says only that it is
/// unknown (spec 11 §3.6).
pub fn item_tooltip(item: &ItemView, heroes: &impl HeroNames) -> Vec<TipLine> {
    use idle_content::progression::Quality;
    if item.quarantined {
        return vec![
            TipLine::new(
                "Unknown item",
                TipTone::Title(theme::quality_colour(Quality::Poor)),
            ),
            TipLine::new(
                format!("{} is not in this game's content", item.item),
                TipTone::Dim,
            ),
        ];
    }
    let quality = item.quality.unwrap_or(Quality::Common);
    // An ability book (issue #68, `[PROG-072]`): the guild's, never worn, applied from the Spellbook.
    if let Some(steps) = item.ability_book {
        let mut lines = vec![
            TipLine::new(
                item.name.clone().unwrap_or_else(|| item.item.clone()),
                TipTone::Title(theme::quality_colour(quality)),
            ),
            TipLine::new("Ability book", TipTone::Dim),
        ];
        if item.count > 1 {
            lines.push(TipLine::new(
                format!("A stack of {}", item.count),
                TipTone::Dim,
            ));
        }
        let what = if steps == 1 {
            "Raises one ability's quality by one step.".to_owned()
        } else {
            format!("Raises one ability's quality by {steps} steps.")
        };
        lines.push(TipLine::new(what, TipTone::Good));
        lines.push(TipLine::new("Use from a hero's Spellbook.", TipTone::Body));
        if item.sell_price_copper > 0 {
            lines.push(TipLine::new(
                format!("Sells for {}", money(u64::from(item.sell_price_copper))),
                TipTone::Dim,
            ));
        }
        return lines;
    }
    let mut lines = vec![
        TipLine::new(
            ranked_name(item),
            TipTone::Title(theme::quality_colour(quality)),
        ),
        // `[PROG-058]` All loot is Bind on Pickup (issue #33), in the client's words and white.
        TipLine::new("Binds when picked up", TipTone::Body),
        TipLine::new(theme::quality_label(quality), TipTone::Dim),
    ];
    if item.count > 1 {
        lines.push(TipLine::new(
            format!("A stack of {}", item.count),
            TipTone::Dim,
        ));
    }
    let mut kind = Vec::new();
    if let Some(slot) = item.slot_kind {
        kind.push(slot_kind_label(slot));
    }
    if let Some(armor) = item.armor_type.and_then(armor_label) {
        kind.push(armor);
    }
    if let Some(weapon) = item.weapon_type {
        kind.push(weapon_label(weapon));
    }
    if !kind.is_empty() {
        lines.push(TipLine::new(kind.join(", "), TipTone::Body));
    }
    if let Some(raw) = &item.raw {
        lines.extend(raw_lines(raw));
    }
    for aura in &item.auras {
        let when = match aura.when {
            ItemAuraWhen::Equip => "Equip",
            ItemAuraWhen::Use => "Use",
        };
        lines.push(TipLine::new(
            format!("{when}: {}", aura.name),
            TipTone::Good,
        ));
        for line in &aura.lines {
            lines.push(TipLine::new(format!("  {line}"), TipTone::Good));
        }
    }
    if item.rank > 0 {
        lines.push(TipLine::new(format!("Rank {}", item.rank), TipTone::Good));
    }
    if item.required_level > 1 {
        lines.push(TipLine::new(
            format!("Requires Level {}", item.required_level),
            TipTone::Body,
        ));
    }
    lines.push(TipLine::new(
        format!("Item Level {}", item.item_level),
        TipTone::Dim,
    ));
    for up in &item.upgrades {
        lines.push(TipLine::new(
            format!("Upgrade for {} (score +{})", heroes.name(up.hero), up.delta),
            TipTone::Good,
        ));
    }
    if let Some(hero) = item.bound_to {
        lines.push(TipLine::new(
            format!("Bound to {}", heroes.name(hero)),
            TipTone::Dim,
        ));
    }
    if item.sell_price_copper > 0 {
        lines.push(TipLine::new(
            format!("Sells for {}", money(u64::from(item.sell_price_copper))),
            TipTone::Money,
        ));
    }
    lines.extend(rank_lines(item));
    lines
}

/// An item's name with its rank, "Cruel Barb +2" (issue #71, `[PRES-142]`); no suffix at rank 0.
pub fn ranked_name(item: &ItemView) -> String {
    let name = item.name.clone().unwrap_or_else(|| item.item.clone());
    if item.rank > 0 {
        format!("{name} +{}", item.rank)
    } else {
        name
    }
}

/// The end of an item's tooltip (issue #71, `[PRES-142]`): for a worn item with bag copies, how many
/// a merge would pour in; then the progress to the next rank, a thin purple bar, always the last line.
/// Nothing when ranks are off (`rank_progress` `(0, 0)`).
fn rank_lines(item: &ItemView) -> Vec<TipLine> {
    let (into, needed) = item.rank_progress;
    if needed == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    if item.copies_ready > 0 {
        let copies = if item.copies_ready == 1 {
            "1 copy".to_owned()
        } else {
            format!("{} copies", item.copies_ready)
        };
        lines.push(TipLine::new(
            format!("{copies} in bags: Merge on the Character tab"),
            TipTone::Good,
        ));
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "a bar's fill; copy counts are far below f32's exact range in play"
    )]
    let fraction = into as f32 / needed as f32;
    lines.push(TipLine::new(
        format!(
            "{into} / {needed} copies to +{}",
            u32::from(item.rank).saturating_add(1)
        ),
        TipTone::Progress { fraction },
    ));
    lines
}

/// A "Currently equipped" panel beside a held loot item's tooltip (issue #11, `[PRES-063]`
/// `[PRES-115]`): whose it is, then what `hero` wears in `slot` (`item_tooltip` of the worn item), or
/// that the slot is empty. A hero's first panel (`first_of_hero`) ends with whether the held item is an
/// upgrade for them, from the sim's score (`RollerView.upgrade`); the hero's other panels do not
/// repeat it.
pub fn worn_tooltip(
    hero: &str,
    slot: Slot,
    worn: Option<&ItemView>,
    upgrade: Option<i64>,
    first_of_hero: bool,
    heroes: &impl HeroNames,
) -> TipPanel {
    let mut lines = vec![TipLine::new(
        format!("Currently equipped: {hero}"),
        TipTone::Dim,
    )];
    match worn {
        Some(item) => lines.extend(item_tooltip(item, heroes)),
        None => lines.push(TipLine::new(
            format!("Nothing in {}", crate::sheet::model::slot_label(slot)),
            TipTone::Dim,
        )),
    }
    if first_of_hero {
        lines.push(match upgrade {
            Some(delta) => TipLine::new(
                format!("Upgrade for {hero} (score +{delta})"),
                TipTone::Good,
            ),
            None => TipLine::new(format!("Not an upgrade for {hero}"), TipTone::Dim),
        });
    }
    TipPanel {
        lines,
        icon: worn.and_then(item_icon),
    }
}

fn kind_colour(kind: AuraKind) -> (bevy::color::Color, &'static str) {
    match kind {
        AuraKind::Buff => (theme::AURA_BUFF, "Buff"),
        AuraKind::Debuff => (theme::AURA_DEBUFF, "Debuff"),
        AuraKind::Hidden => (theme::TEXT, "Hidden"),
    }
}

/// `aura_tooltip` (spec 10 §3.8): name, kind, stacks, time left as of `now`, and the modifier lines
/// (`snapshot::aura_lines`, which an `AuraView` does not carry).
pub fn aura_tooltip(aura: &AuraView, lines: &[String], now: Tick) -> Vec<TipLine> {
    let (colour, kind) = kind_colour(aura.kind);
    let mut out = vec![
        TipLine::new(aura.name.clone(), TipTone::Title(colour)),
        TipLine::new(kind, TipTone::Dim),
    ];
    if aura.stacks > 1 {
        out.push(TipLine::new(
            format!("{} stacks", aura.stacks),
            TipTone::Body,
        ));
    }
    if let Some(until) = aura.until {
        out.push(TipLine::new(
            format!("{} left", seconds(until.0.saturating_sub(now.0))),
            TipTone::Dim,
        ));
    }
    out.extend(lines.iter().map(|l| TipLine::new(l.clone(), TipTone::Good)));
    out
}

/// A boon card's tooltip (spec 10 §3.8, from Phase 5): the boon's name in its category's colour, what
/// kind it is and whether it stacks, its aura as content has it ([`aura_def_tooltip`] after the name),
/// and the downside the offer drew, in red.
pub fn boon_tooltip(
    db: &ContentDb,
    boon: &idle_content::run::BoonDef,
    downside: Option<&str>,
) -> Vec<TipLine> {
    let mut out = vec![TipLine::new(
        boon.name.clone(),
        TipTone::Title(theme::boon_colour(boon.category)),
    )];
    let category = crate::choice_ui::category_label(boon.category);
    out.push(TipLine::new(
        if boon.stackable && boon.max_stacks > 1 {
            format!("{category} boon, stacks to {}", boon.max_stacks)
        } else {
            format!("{category} boon")
        },
        TipTone::Dim,
    ));
    out.extend(aura_def_tooltip(db, boon.aura.as_str()).into_iter().skip(1));
    if let Some(downside) = downside {
        let mut lines = aura_def_tooltip(db, downside).into_iter();
        if let Some(name) = lines.next() {
            out.push(TipLine::new(
                format!("Downside: {}", name.text),
                TipTone::Bad,
            ));
        }
        out.extend(
            aura_lines(db, downside)
                .into_iter()
                .map(|l| TipLine::new(l, TipTone::Bad)),
        );
    }
    out
}

/// An aura by id as content has it, for a trait or a talent: name, how long, and its lines.
pub fn aura_def_tooltip(db: &ContentDb, aura: &str) -> Vec<TipLine> {
    let Some(def) = idle_content::id::AuraId::new(aura)
        .ok()
        .and_then(|id| db.by_id(&id))
    else {
        return vec![TipLine::new(aura, TipTone::Dim)];
    };
    let (colour, kind) = kind_colour(def.kind);
    let mut out = vec![TipLine::new(def.name.clone(), TipTone::Title(colour))];
    let lasts = match (def.scope, def.duration_ticks) {
        (AuraScope::Permanent, _) => "Permanent".to_owned(),
        (_, Some(ticks)) => format!("{kind}, lasts {}", seconds(u64::from(ticks))),
        (AuraScope::Combat, None) => format!("{kind}, for the fight"),
        (AuraScope::Run, None) => format!("{kind}, for the run"),
    };
    out.push(TipLine::new(lasts, TipTone::Dim));
    out.extend(
        aura_lines(db, aura)
            .into_iter()
            .map(|l| TipLine::new(l, TipTone::Good)),
    );
    out
}

fn cost_line(db: &ContentDb, cost: &Cost) -> Option<String> {
    let resource = cost.resource.map_or("resource", resource_label);
    if cost.amount > 0 {
        Some(format!(
            "{} {resource}",
            resource_amount(db, cost.resource, i64::from(cost.amount))
        ))
    } else if cost.percent_bp > 0 {
        Some(format!(
            "{} of base {resource}",
            percent_bp(cost.percent_bp)
        ))
    } else {
        None
    }
}

fn who_words(who: Who) -> &'static str {
    match who {
        Who::Caster => " on themself",
        Who::Target => "",
        Who::Tank => " on the tank",
        Who::LowestHpAlly => " on the most hurt ally",
        Who::AllAllies => " on every ally",
        Who::AllEnemies => " on every enemy",
        Who::Attacker => " on the attacker",
    }
}

/// "12 + 50% of Attack Power", or either half alone.
#[cfg(test)]
fn amount(flat: i32, coef_bp: i32, scaling: Scaling) -> String {
    amount_at(flat, coef_bp, scaling, BASE_POWER_BP)
}

/// Full power, 100%: a quality's power over it scales an ability's amounts (`[ABIL-066]`).
const BASE_POWER_BP: u32 = 10_000;

/// [`amount`] at `power_bp` of full power: the flat part and the coefficient both scale, rounding
/// down, as a learned ability's quality scales its damage and healing (issue #68).
fn amount_at(flat: i32, coef_bp: i32, scaling: Scaling, power_bp: u32) -> String {
    let scale = |n: i32| {
        i32::try_from(i64::from(n) * i64::from(power_bp) / i64::from(BASE_POWER_BP)).unwrap_or(n)
    };
    let (flat, coef_bp) = (scale(flat), scale(coef_bp));
    let scaled = match scaling {
        Scaling::None => None,
        Scaling::AttackPower => Some("Attack Power"),
        Scaling::SpellPower => Some("Spell Power"),
    }
    .filter(|_| coef_bp != 0)
    .map(|stat| format!("{} of {stat}", percent_bp(coef_bp)));
    match (flat, scaled) {
        (0, Some(scaled)) => scaled,
        (flat, Some(scaled)) => format!("{flat} + {scaled}"),
        (flat, None) => flat.to_string(),
    }
}

/// One line per effect, nested ones after a lead-in.
fn effect_lines(db: &ContentDb, effect: &Effect, power_bp: u32, out: &mut Vec<String>) {
    let ability = |id: &str| name_of::<kind::Ability>(db, id, |d| d.name.clone());
    let aura = |id: &str| name_of::<kind::Aura>(db, id, |d| d.name.clone());
    match effect {
        Effect::Damage {
            school,
            flat,
            coef_bp,
            scaling,
            ..
        } => out.push(format!(
            "Deals {} {} damage",
            amount_at(*flat, *coef_bp, *scaling, power_bp),
            school_label(*school)
        )),
        Effect::Heal {
            flat,
            coef_bp,
            scaling,
            ..
        } => out.push(format!(
            "Heals {}",
            amount_at(*flat, *coef_bp, *scaling, power_bp)
        )),
        Effect::ApplyAura {
            aura: id,
            stacks,
            on,
            ..
        } => {
            let stacks = if *stacks > 1 {
                format!(" ({stacks} stacks)")
            } else {
                String::new()
            };
            out.push(format!(
                "Applies {}{stacks}{}",
                aura(id.as_str()),
                who_words(*on)
            ));
            out.extend(
                aura_lines(db, id.as_str())
                    .into_iter()
                    .map(|l| format!("  {l}")),
            );
        }
        Effect::RemoveAura {
            aura: id, max, on, ..
        } => out.push(match id {
            Some(id) => format!("Removes {}{}", aura(id.as_str()), who_words(*on)),
            None => format!("Removes up to {max} effects{}", who_words(*on)),
        }),
        Effect::Taunt => out.push("Taunts the target".to_owned()),
        Effect::ModifyResource {
            resource,
            flat,
            max_bp,
            on,
        } => {
            let name = resource.map_or("resource", resource_label);
            let how = if *max_bp != 0 {
                format!("{} of maximum", percent_bp(*max_bp))
            } else {
                let shown = resource_amount(db, *resource, i64::from(*flat));
                if *flat < 0 {
                    shown
                } else {
                    format!("+{shown}")
                }
            };
            out.push(format!("{how} {name}{}", who_words(*on)));
        }
        Effect::Interrupt => out.push("Interrupts a cast".to_owned()),
        Effect::Flee { on } => out.push(format!("Flees{}", who_words(*on))),
        Effect::Resurrect { hp_bp, .. } => out.push(format!(
            "Brings a fallen ally back with {} health",
            percent_bp(*hp_bp)
        )),
        Effect::Summon { creature, .. } => out.push(format!(
            "Summons {}",
            name_of::<kind::Creature>(db, creature.as_str(), |d| d.name.clone())
        )),
        Effect::TriggerAbility { ability: id, .. } => {
            out.push(format!("Also uses {}", ability(id.as_str())));
        }
        Effect::Activate { .. } => out.push("Calls in the rest of the pack".to_owned()),
        Effect::ModifyThreat { on, .. } => out.push(format!("Changes threat{}", who_words(*on))),
        Effect::Chance { bp, then } => {
            out.push(format!("{} chance:", percent_bp(*bp)));
            let mut inner = Vec::new();
            for effect in then {
                effect_lines(db, effect, power_bp, &mut inner);
            }
            out.extend(inner.into_iter().map(|l| format!("  {l}")));
        }
        Effect::Conditional {
            then, otherwise, ..
        } => {
            let mut inner = Vec::new();
            for effect in then {
                effect_lines(db, effect, power_bp, &mut inner);
            }
            out.push("When its condition holds:".to_owned());
            out.extend(inner.into_iter().map(|l| format!("  {l}")));
            if !otherwise.is_empty() {
                let mut inner = Vec::new();
                for effect in otherwise {
                    effect_lines(db, effect, power_bp, &mut inner);
                }
                out.push("Otherwise:".to_owned());
                out.extend(inner.into_iter().map(|l| format!("  {l}")));
            }
        }
    }
}

/// `ability_tooltip` (spec 10 §3.8): cost, cast, cooldown and what each effect does, from content's
/// display data for the ability (ADR-0047). Numbers are content's, before any stat scales them.
/// With a learned ability's `quality` (issue #68, `[PRES-139]`): the name in the quality's colour, a
/// quality line naming its power, and the damage and healing amounts × that power
/// (`tuning:abilities` `quality_power_bp`, `[ABIL-066]`).
pub fn ability_tooltip(
    db: &ContentDb,
    ability: &AbilityDef,
    quality: Option<Rarity>,
) -> Vec<TipLine> {
    let title = quality.map_or_else(
        || theme::school_colour(ability.school),
        theme::rarity_colour,
    );
    let mut out = vec![TipLine::new(ability.name.clone(), TipTone::Title(title))];
    let power_bp = quality.map_or(BASE_POWER_BP, |q| {
        *db.tuning().abilities.quality_power_bp.get(q)
    });
    if let Some(quality) = quality {
        let line = if power_bp == BASE_POWER_BP {
            theme::rarity_label(quality).to_owned()
        } else {
            format!(
                "{}: {} damage, healing and absorbs",
                theme::rarity_label(quality),
                percent_bp(i32::try_from(power_bp).unwrap_or(i32::MAX))
            )
        };
        out.push(TipLine::new(
            line,
            TipTone::Title(theme::rarity_colour(quality)),
        ));
    }
    let mut facts = Vec::new();
    if let Some(cost) = cost_line(db, &ability.cost) {
        facts.push(cost);
    }
    facts.push(if ability.cast_ticks == 0 {
        "Instant".to_owned()
    } else {
        format!("{} cast", seconds(u64::from(ability.cast_ticks)))
    });
    if ability.cooldown_ticks > 0 {
        facts.push(format!(
            "{} cooldown",
            seconds(u64::from(ability.cooldown_ticks))
        ));
    }
    out.push(TipLine::new(facts.join(", "), TipTone::Dim));
    if quality.is_none() && ability.unlock_level > 1 {
        out.push(TipLine::new(
            format!("From level {}", ability.unlock_level),
            TipTone::Dim,
        ));
    }
    let mut lines = Vec::new();
    for effect in &ability.effects {
        effect_lines(db, effect, power_bp, &mut lines);
    }
    out.extend(lines.into_iter().map(|l| TipLine::new(l, TipTone::Good)));
    out
}

/// A trait: name, flavour, and its aura's lines (spec 07 §3.4).
pub fn trait_tooltip(db: &ContentDb, id: &str) -> Vec<TipLine> {
    let Some(def) = idle_content::id::TraitId::new(id)
        .ok()
        .and_then(|i| db.by_id(&i))
    else {
        return vec![TipLine::new(id, TipTone::Dim)];
    };
    let mut out = vec![TipLine::new(
        def.name.clone(),
        TipTone::Title(theme::TEXT_TITLE),
    )];
    if !def.flavor.is_empty() {
        out.push(TipLine::new(def.flavor.clone(), TipTone::Dim));
    }
    if let Some(aura) = &def.aura {
        out.extend(
            aura_lines(db, aura.as_str())
                .into_iter()
                .map(|l| TipLine::new(l, TipTone::Good)),
        );
    }
    if def.gambit_inject.is_some() {
        out.push(TipLine::new(
            "Changes what they choose to do in a fight",
            TipTone::Body,
        ));
    }
    out
}

/// A talent: name, tier, its description, then what it grants, an aura's lines or an ability's tooltip.
pub fn talent_tooltip(db: &ContentDb, talent: &TalentDef) -> Vec<TipLine> {
    let mut out = vec![
        TipLine::new(talent.name.clone(), TipTone::Title(theme::TEXT_TITLE)),
        TipLine::new(format!("Level {} talent", talent.tier), TipTone::Dim),
    ];
    if !talent.description.is_empty() {
        out.push(TipLine::new(talent.description.clone(), TipTone::Body));
    }
    match &talent.grant {
        TalentGrant::Aura(aura) => out.extend(
            aura_lines(db, aura.as_str())
                .into_iter()
                .map(|l| TipLine::new(l, TipTone::Good)),
        ),
        TalentGrant::Ability(ability) => {
            if let Some(def) = db.by_id(ability) {
                out.push(TipLine::new("Grants:", TipTone::Dim));
                out.extend(ability_tooltip(db, def, None));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use idle_content::progression::Quality;
    use idle_sim::snapshot::{ContributionView, ItemAuraView, UpgradeView};
    use idle_sim::state::ItemInstanceId;
    use idle_sim::stats::StatAdds;

    struct Two;
    impl HeroNames for Two {
        fn name(&self, hero: HeroId) -> String {
            ["Hallkeep", "Brann"][hero.0 as usize - 1].to_owned()
        }
    }

    fn text(lines: &[TipLine]) -> Vec<&str> {
        lines.iter().map(|l| l.text.as_str()).collect()
    }

    /// A blue two-handed axe in the bank, an upgrade for one hero and wearable by both.
    fn axe() -> ItemView {
        ItemView {
            id: ItemInstanceId(7),
            item: "item:fixture_axe".to_owned(),
            name: Some("Fixture Cleaver".to_owned()),
            icon: Some("INV_Axe_09".to_owned()),
            quality: Some(Quality::Rare),
            slot_kind: Some(SlotKind::TwoHand),
            armor_type: None,
            weapon_type: Some(WeaponType::Axe2H),
            raw: Some(RawWowStats {
                str: 12,
                sta: 7,
                dps_x100: 1450,
                speed_ms: 3300,
                crit_bp: 100,
                ..RawWowStats::default()
            }),
            required_level: 20,
            item_level: 25,
            count: 1,
            sell_price_copper: 12_345,
            bound_to: Some(HeroId(1)),
            holder: None,
            quarantined: false,
            upgrades: vec![UpgradeView {
                hero: HeroId(1),
                delta: 42,
            }],
            contributions: vec![
                ContributionView {
                    hero: HeroId(1),
                    adds: StatAdds {
                        health: 70,
                        attack_power: 58,
                        crit_bp: 100,
                        ..StatAdds::default()
                    },
                },
                ContributionView {
                    hero: HeroId(2),
                    adds: StatAdds {
                        health: 70,
                        attack_power: 24,
                        crit_bp: 100,
                        ..StatAdds::default()
                    },
                },
            ],
            auras: vec![ItemAuraView {
                when: ItemAuraWhen::Equip,
                aura: "aura:fixture".to_owned(),
                name: "Fury".to_owned(),
                icon: None,
                scope: AuraScope::Permanent,
                duration_ticks: None,
                lines: vec!["+5% Health".to_owned()],
            }],
            ability_book: None,
            merged: 0,
            rank: 0,
            rank_progress: (0, 0),
            copies_ready: 0,
            copy_of_worn: false,
        }
    }

    // [PRES-063] [PRES-115] issue #11: a worn-gear panel names the hero, then the worn item's own
    // tooltip and its icon; the hero's first panel says whether the held item is an upgrade; an empty
    // slot says so.
    #[test]
    fn a_worn_tooltip_names_the_hero_and_the_item() {
        let axe = axe();
        let panel = worn_tooltip("Brann", Slot::MainHand, Some(&axe), Some(9), true, &Two);
        let words = text(&panel.lines);
        assert_eq!(words.first(), Some(&"Currently equipped: Brann"));
        assert_eq!(words.get(1), Some(&"Fixture Cleaver"));
        assert_eq!(words.last(), Some(&"Upgrade for Brann (score +9)"));
        assert_eq!(panel.icon, Some(IconRef("INV_Axe_09".to_owned())));

        let empty = worn_tooltip("Brann", Slot::OffHand, None, None, true, &Two);
        assert_eq!(
            text(&empty.lines),
            [
                "Currently equipped: Brann",
                "Nothing in Off Hand",
                "Not an upgrade for Brann"
            ]
        );
        assert_eq!(empty.icon, None);

        let later = worn_tooltip("Brann", Slot::OffHand, None, Some(9), false, &Two);
        assert_eq!(
            text(&later.lines),
            ["Currently equipped: Brann", "Nothing in Off Hand"]
        );
    }

    // [PRES-063] [PRES-061] spec 10 §8, issue #9: an item's tooltip from a fixture, line for line:
    // quality in colour and in words, the raw stats, and no line per hero for what they convert to.
    #[test]
    fn an_items_tooltip_has_raw_stats_and_no_per_hero_lines() {
        let lines = item_tooltip(&axe(), &Two);
        assert_eq!(
            text(&lines),
            [
                "Fixture Cleaver",
                "Binds when picked up",
                "Rare",
                "Two-Hand, Axe",
                "14.50 damage per second",
                "Speed 3.30",
                "+12 Strength",
                "+7 Stamina",
                "Equip: Improves your chance to get a critical strike by 1%.",
                "Equip: Fury",
                "  +5% Health",
                "Requires Level 20",
                "Item Level 25",
                "Upgrade for Hallkeep (score +42)",
                "Bound to Hallkeep",
                "Sells for 1g 23s 45c",
            ]
        );
        assert_eq!(
            lines[0].tone,
            TipTone::Title(theme::quality_colour(Quality::Rare))
        );
        assert_eq!(lines[15].tone, TipTone::Money);
        assert!(!text(&lines).iter().any(|l| l.starts_with("For ")));
    }

    // Armour with a resource stat: plate's armour line and the raw stats, nothing per hero (issue #9).
    #[test]
    fn armour_and_a_resource_are_worded() {
        let item = ItemView {
            name: Some("Fixture Helm".to_owned()),
            quality: Some(Quality::Uncommon),
            slot_kind: Some(SlotKind::Head),
            armor_type: Some(ArmorType::Plate),
            weapon_type: None,
            raw: Some(RawWowStats {
                armor: 310,
                intellect: 5,
                mp5: 2,
                ..RawWowStats::default()
            }),
            required_level: 1,
            bound_to: None,
            holder: None,
            upgrades: vec![],
            auras: vec![],
            ability_book: None,
            merged: 0,
            rank: 0,
            rank_progress: (0, 0),
            copies_ready: 0,
            copy_of_worn: false,
            sell_price_copper: 0,
            contributions: vec![ContributionView {
                hero: HeroId(2),
                adds: StatAdds {
                    armor: 310,
                    resource_max: 75,
                    mana_per_5s: 2,
                    ..StatAdds::default()
                },
            }],
            ..axe()
        };
        assert_eq!(
            text(&item_tooltip(&item, &Two)),
            [
                "Fixture Helm",
                "Binds when picked up",
                "Uncommon",
                "Head, Plate",
                "310 Armor",
                "+5 Intellect",
                "Equip: Restores 2 mana per 5 sec.",
                "Item Level 25",
            ]
        );
    }

    // [PRES-063] [PROG-058] Every item is Bind on Pickup (issue #33): its tooltip says so in white right
    // under the name, before the stats, bound yet or not.
    #[test]
    fn every_item_tooltip_says_binds_when_picked_up() {
        for bound_to in [None, Some(HeroId(2))] {
            let lines = item_tooltip(&ItemView { bound_to, ..axe() }, &Two);
            assert_eq!(lines[1].text, "Binds when picked up");
            assert_eq!(lines[1].tone, TipTone::Body);
        }
    }

    // [PRES-063] issue #9: the icon an item's tooltip shows is the view's, and none for a quarantined
    // item or one without an icon.
    #[test]
    fn an_items_icon_is_its_views() {
        assert_eq!(item_icon(&axe()), Some(IconRef("INV_Axe_09".to_owned())));
        let gone = ItemView {
            quarantined: true,
            ..axe()
        };
        assert_eq!(item_icon(&gone), None);
        for icon in [None, Some(String::new())] {
            assert_eq!(item_icon(&ItemView { icon, ..axe() }), None);
        }
    }

    // Spec 11 §3.6: an item content no longer has reads "Unknown item", and nothing more about it.
    #[test]
    fn a_quarantined_item_is_unknown() {
        let item = ItemView {
            quarantined: true,
            name: None,
            rank: 2,
            rank_progress: (5, 80),
            ..axe()
        };
        assert_eq!(
            text(&item_tooltip(&item, &Two)),
            [
                "Unknown item",
                "item:fixture_axe is not in this game's content"
            ]
        );
    }

    // [PRES-142] issue #71: a worn, ranked item's tooltip has "Rank N", the copies ready, and ends
    // with the purple progress bar into the next rank.
    #[test]
    fn tooltip_shows_rank_progress_bar_last() {
        let item = ItemView {
            merged: 72,
            rank: 2,
            rank_progress: (12, 80),
            copies_ready: 23,
            ..axe()
        };
        let lines = item_tooltip(&item, &Two);
        let shown = text(&lines);
        assert!(shown.contains(&"Rank 2"), "{shown:?}");
        assert!(
            shown.contains(&"23 copies in bags: Merge on the Character tab"),
            "{shown:?}"
        );
        let last = lines.last().expect("lines");
        assert_eq!(last.text, "12 / 80 copies to +3");
        assert_eq!(last.tone, TipTone::Progress { fraction: 0.15 });
        let bars = lines
            .iter()
            .filter(|l| matches!(l.tone, TipTone::Progress { .. }))
            .count();
        assert_eq!(bars, 1);
    }

    // [PRES-142] A ranked item's name carries "+N" in the title; rank 0 has no suffix.
    #[test]
    fn ranked_item_name_has_suffix() {
        let ranked = ItemView {
            rank: 2,
            rank_progress: (0, 80),
            ..axe()
        };
        assert_eq!(item_tooltip(&ranked, &Two)[0].text, "Fixture Cleaver +2");
        assert_eq!(item_tooltip(&axe(), &Two)[0].text, "Fixture Cleaver");
    }

    // [PRES-142] An unranked item shows an empty bar toward +1 at the first step's 20 copies, and no
    // "Rank" line; with ranks off (`(0, 0)`) there is no bar at all.
    #[test]
    fn unranked_item_has_bar_from_zero_of_20() {
        let fresh = ItemView {
            rank_progress: (0, 20),
            ..axe()
        };
        let lines = item_tooltip(&fresh, &Two);
        let last = lines.last().expect("lines");
        assert_eq!(last.text, "0 / 20 copies to +1");
        assert_eq!(last.tone, TipTone::Progress { fraction: 0.0 });
        assert!(!text(&lines).iter().any(|l| l.starts_with("Rank ")));
        assert!(
            !item_tooltip(&axe(), &Two)
                .iter()
                .any(|l| matches!(l.tone, TipTone::Progress { .. }))
        );
    }

    // [PRES-063] spec 10 §8: an aura's tooltip from a fixture: kind, stacks, time left, its lines.
    #[test]
    fn an_auras_tooltip_has_stacks_time_and_lines() {
        let aura = AuraView {
            aura: "aura:fixture_sunder".to_owned(),
            name: "Sunder Armor".to_owned(),
            icon: None,
            kind: AuraKind::Debuff,
            stacks: 3,
            until: Some(Tick(1_275)),
        };
        let lines = aura_tooltip(&aura, &["-270 Armor".to_owned()], Tick(1_000));
        assert_eq!(
            text(&lines),
            [
                "Sunder Armor",
                "Debuff",
                "3 stacks",
                "27.5 s left",
                "-270 Armor"
            ]
        );
        assert_eq!(lines[0].tone, TipTone::Title(theme::AURA_DEBUFF));
        let lasting = AuraView {
            stacks: 1,
            until: None,
            kind: AuraKind::Buff,
            ..aura
        };
        assert_eq!(
            text(&aura_tooltip(&lasting, &[], Tick(0))),
            ["Sunder Armor", "Buff"]
        );
    }

    #[test]
    fn numbers_read_as_the_client_writes_them() {
        assert_eq!(percent_bp(250), "2.5%");
        assert_eq!(percent_bp(1000), "10%");
        assert_eq!(percent_bp(-525), "-5.25%");
        assert_eq!(seconds(25), "2.5 s");
        assert_eq!(seconds(60), "6 s");
        assert_eq!(
            amount(12, 5000, Scaling::AttackPower),
            "12 + 50% of Attack Power"
        );
        assert_eq!(
            amount(0, 4286, Scaling::SpellPower),
            "42.86% of Spell Power"
        );
        assert_eq!(amount(30, 0, Scaling::None), "30");
    }

    fn base() -> ContentDb {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        idle_content::load_dir(dir).expect("the base pack")
    }

    // [PRES-050] Every ability, trait and talent in content has a tooltip with its name first, and every
    // ability says its cast and at least one effect.
    #[test]
    fn every_ability_trait_and_talent_in_content_has_one() {
        let db = base();
        for (_, ability) in db.table::<kind::Ability>().iter() {
            let lines = ability_tooltip(&db, ability, None);
            assert_eq!(lines[0].text, ability.name);
            assert!(lines.len() >= 3, "{}: {:?}", ability.id, text(&lines));
        }
        for (_, def) in db.table::<kind::Trait>().iter() {
            assert_eq!(trait_tooltip(&db, def.id.as_str())[0].text, def.name);
        }
        for (_, talent) in db.table::<kind::Talent>().iter() {
            let lines = talent_tooltip(&db, talent);
            assert_eq!(lines[0].text, talent.name);
            assert!(lines.len() >= 3, "{}: {:?}", talent.id, text(&lines));
        }
    }

    // Rage reads out of 100, as in the client, though the sim keeps it out of `rage_max` (1000): Sunder
    // Armor's 150 is 15 Rage. Mana is as the sim has it.
    #[test]
    fn rage_reads_out_of_a_hundred() {
        let db = base();
        assert_eq!(resource_amount(&db, Some(Resource::Rage), 1000), "100");
        assert_eq!(resource_amount(&db, Some(Resource::Rage), 155), "15.5");
        assert_eq!(resource_amount(&db, Some(Resource::Mana), 150), "150");
        let sunder = idle_content::id::AbilityId::new("ability:warrior.sunder_armor")
            .ok()
            .and_then(|id| db.by_id(&id))
            .expect("Sunder Armor");
        assert!(
            ability_tooltip(&db, sunder, None)[1]
                .text
                .starts_with("15 Rage"),
            "{:?}",
            text(&ability_tooltip(&db, sunder, None))
        );
    }

    // [PRES-063] D10 of Phase 5: Energy reads out of 100 like Rage, though the sim keeps it out of
    // `energy_max` (1000): Sinister Strike's 450 is 45 Energy, and a full bar of 1000 is 100.
    #[test]
    fn energy_reads_out_of_a_hundred() {
        let db = base();
        assert_eq!(resource_amount(&db, Some(Resource::Energy), 1000), "100");
        assert_eq!(resource_amount(&db, Some(Resource::Energy), 455), "45.5");
        assert_eq!(resource_amount(&db, None, 70), "70");
        let strike = idle_content::id::AbilityId::new("ability:rogue.sinister_strike")
            .ok()
            .and_then(|id| db.by_id(&id))
            .expect("Sinister Strike");
        assert!(
            ability_tooltip(&db, strike, None)[1]
                .text
                .starts_with("45 Energy"),
            "{:?}",
            text(&ability_tooltip(&db, strike, None))
        );
    }

    // [PRES-139] [ABIL-066] issue #68: a learned ability's tooltip has its name in the quality's
    // colour, a quality line with its power, and its amounts × that power; Common reads as content.
    #[test]
    fn a_learned_abilitys_tooltip_shows_its_quality() {
        let db = base();
        let fireball = idle_content::id::AbilityId::new("ability:mage.fireball")
            .ok()
            .and_then(|id| db.by_id(&id))
            .expect("Fireball");
        let common = ability_tooltip(&db, fireball, Some(Rarity::Common));
        assert_eq!(common[0].text, "Fireball");
        assert_eq!(
            common[0].tone,
            TipTone::Title(theme::rarity_colour(Rarity::Common))
        );
        assert_eq!(common[1].text, "Common");
        let plain = text(&ability_tooltip(&db, fireball, None)).join("|");
        assert!(
            plain.contains("Deals 18 + 542.8% of Spell Power"),
            "{plain}"
        );
        assert!(
            text(&common)
                .join("|")
                .contains("Deals 18 + 542.8% of Spell Power"),
            "{:?}",
            text(&common)
        );
        let epic = ability_tooltip(&db, fireball, Some(Rarity::Epic));
        assert_eq!(
            epic[0].tone,
            TipTone::Title(theme::rarity_colour(Rarity::Epic))
        );
        assert_eq!(epic[1].text, "Epic: 145% damage, healing and absorbs");
        let words = text(&epic).join("|");
        assert!(
            words.contains("Deals 26 + 787.06% of Spell Power"),
            "{words}"
        );
        assert!(!words.contains("From level"), "{words}");
    }
}
