//! Which clip an ability plays (spec 10 §3.6, §4): its `visual.anim` and what the unit has in its hands, to
//! an `AnimationId`. An ability with no `anim` is a proc or a stance and moves nobody, and a row of content
//! this table does not have plays nothing rather than failing; a test holds every `anim` in the pack to a row.

use std::collections::BTreeMap;

use idle_content::ContentDb;
use idle_content::common::{Role, School};
use idle_content::id::{AbilityId, SpecId, kind};
use idle_content::progression::{Slot, WeaponType};
use idle_render::AnimationId;
use idle_sim::events::UnitVisual;

/// What is in a hand, as far as the pack can say. A creature's weapon is a display id, and the pack holds
/// only some of those as items, so "something, of a kind nobody knows" is a real answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    Nothing,
    Unknown,
    Is(WeaponType),
}

/// A unit's hands, for choosing a clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hands {
    pub main: Held,
    pub ranged: Held,
}

/// Item display ids to weapon types, read from the pack once.
#[derive(Clone, Debug, Default)]
pub struct Weapons(BTreeMap<u32, WeaponType>);

impl Weapons {
    pub fn of(content: &ContentDb) -> Self {
        let mut weapons = BTreeMap::new();
        for (_, item) in content.table::<kind::Item>().iter() {
            if let Some(weapon) = item.weapon_type {
                weapons.entry(item.display_id).or_insert(weapon);
            }
        }
        Self(weapons)
    }

    fn held(&self, display: Option<u32>) -> Held {
        match display {
            None => Held::Nothing,
            Some(display) => self.0.get(&display).map_or(Held::Unknown, |w| Held::Is(*w)),
        }
    }

    pub fn hands(&self, visual: &UnitVisual) -> Hands {
        let (main, ranged) = match visual {
            UnitVisual::Creature { held, .. } => (held.main_hand, held.ranged),
            UnitVisual::Character(look) => (
                look.gear.get(&Slot::MainHand).copied(),
                look.gear.get(&Slot::Ranged).copied(),
            ),
        };
        Hands {
            main: self.held(main),
            ranged: self.held(ranged),
        }
    }
}

/// The loop a cast holds until it resolves, for an ability that shows one (spec 10's change log, 3.2.4). A
/// shot being aimed has no such row, and stands.
pub fn cast_loop(anim: &str) -> Option<AnimationId> {
    match anim {
        "spell_cast_directed" => Some(AnimationId::READY_SPELL_DIRECTED),
        "spell_cast_omni" => Some(AnimationId::READY_SPELL_OMNI),
        "spell_channel_directed" => Some(AnimationId::CHANNEL_CAST_DIRECTED),
        "spell_channel_omni" => Some(AnimationId::CHANNEL_CAST_OMNI),
        _ => None,
    }
}

/// The one-shot `AbilityUsed` plays. `school` only says whether a ranged attack with nothing in the slot is
/// a shot or a wand's bolt.
pub fn one_shot(anim: &str, hands: Hands, school: School) -> Option<AnimationId> {
    match anim {
        "attack_1h" => Some(melee(hands.main, AnimationId::ATTACK_1H)),
        "attack_2h" => Some(melee(hands.main, AnimationId::ATTACK_2H)),
        "attack_unarmed" => Some(AnimationId::ATTACK_UNARMED),
        "attack_ranged" => Some(ranged(hands.ranged, school)),
        "attack_thrown" => Some(AnimationId::ATTACK_THROWN),
        "battle_roar" => Some(AnimationId::BATTLE_ROAR),
        "spell_cast_directed" => Some(AnimationId::SPELL_CAST_DIRECTED),
        "spell_cast_omni" => Some(AnimationId::SPELL_CAST_OMNI),
        // The client has no `SpellChannel*` (spec 10's change log, 4.0.6). An instant channel plays its row
        // once, and a cast one has held it until now.
        "spell_channel_directed" => Some(AnimationId::CHANNEL_CAST_DIRECTED),
        "spell_channel_omni" => Some(AnimationId::CHANNEL_CAST_OMNI),
        _ => None,
    }
}

/// A swing goes by the weapon in the hand, and by what content asked for if nobody knows what that is.
const fn melee(main: Held, asked: AnimationId) -> AnimationId {
    match main {
        Held::Nothing | Held::Is(WeaponType::Fist) => AnimationId::ATTACK_UNARMED,
        Held::Unknown => asked,
        Held::Is(WeaponType::Sword2H | WeaponType::Axe2H | WeaponType::Mace2H) => {
            AnimationId::ATTACK_2H
        }
        Held::Is(WeaponType::Polearm | WeaponType::Staff) => AnimationId::ATTACK_2HL,
        Held::Is(_) => AnimationId::ATTACK_1H,
    }
}

fn ranged(weapon: Held, school: School) -> AnimationId {
    match weapon {
        Held::Is(WeaponType::Gun) => AnimationId::ATTACK_RIFLE,
        Held::Is(WeaponType::Thrown) => AnimationId::ATTACK_THROWN,
        Held::Is(WeaponType::Wand) => AnimationId::SPELL_CAST_DIRECTED,
        Held::Nothing | Held::Unknown if school != School::Physical => {
            AnimationId::SPELL_CAST_DIRECTED
        }
        _ => AnimationId::ATTACK_BOW,
    }
}

/// `visual.anim` and school of an ability, by the id on the event (`[ABIL-033]`).
pub fn of_ability<'a>(content: &'a ContentDb, ability: &str) -> Option<(&'a str, School)> {
    let def = content.by_id(&AbilityId::new(ability).ok()?)?;
    Some((def.visual.anim.as_deref()?, def.school))
}

/// Where a party member stands (spec 10 §3.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Station {
    Tank,
    Melee,
    Healer,
    Ranged,
}

/// A spec's place, from its data: a `Dps` is melee if its kit swings anything. A spec content does not
/// know cannot come from the sim, and stands in front.
pub fn station_of(content: &ContentDb, spec: &str) -> Station {
    let Some(def) = SpecId::new(spec).ok().and_then(|id| content.by_id(&id)) else {
        return Station::Melee;
    };
    match def.role {
        Role::Tank => Station::Tank,
        Role::Healer => Station::Healer,
        Role::Dps => {
            let swings = def.kit.iter().any(|ability| {
                content.by_id(ability).is_some_and(|def| {
                    matches!(
                        def.visual.anim.as_deref(),
                        Some("attack_1h" | "attack_2h" | "attack_unarmed")
                    )
                })
            });
            if swings {
                Station::Melee
            } else {
                Station::Ranged
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn db() -> ContentDb {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        idle_content::load_dir(path).expect("the base pack")
    }

    const fn hands(main: Held, ranged: Held) -> Hands {
        Hands { main, ranged }
    }

    // Spec 10 §3.6, §4: every `anim` in the pack has a row in the port's table, in any hands, and each
    // spell's hold is a loop of the kind its own one-shot is.
    #[test]
    fn every_anim_in_content_maps_to_a_row() {
        let content = db();
        let any_hands = [
            hands(Held::Nothing, Held::Nothing),
            hands(Held::Unknown, Held::Unknown),
            hands(Held::Is(WeaponType::Sword), Held::Is(WeaponType::Bow)),
            hands(Held::Is(WeaponType::Staff), Held::Is(WeaponType::Wand)),
            hands(Held::Is(WeaponType::Mace2H), Held::Is(WeaponType::Gun)),
        ];
        let rows: Vec<AnimationId> = AnimationId::TABLE.iter().map(|(id, _)| *id).collect();
        let mut seen = 0;
        for (_, ability) in content.table::<kind::Ability>().iter() {
            let Some(anim) = ability.visual.anim.as_deref() else {
                continue;
            };
            seen += 1;
            for hands in any_hands {
                let row = one_shot(anim, hands, ability.school);
                let row = row.unwrap_or_else(|| panic!("{}: {anim}", ability.id.as_str()));
                assert!(rows.contains(&row), "{anim} plays {row:?}");
            }
            if let Some(hold) = cast_loop(anim) {
                assert!(rows.contains(&hold), "{anim} holds {hold:?}");
            }
        }
        assert!(seen > 140, "{seen}");
    }

    // Spec 10 §3.6, §4: the weapon chooses the swing and the shot.
    #[test]
    fn the_weapon_in_the_hand_chooses_the_clip() {
        let physical = School::Physical;
        let main = |w| hands(Held::Is(w), Held::Nothing);
        let swing = |w| one_shot("attack_1h", main(w), physical);
        assert_eq!(swing(WeaponType::Sword), Some(AnimationId::ATTACK_1H));
        assert_eq!(swing(WeaponType::Dagger), Some(AnimationId::ATTACK_1H));
        assert_eq!(swing(WeaponType::Axe2H), Some(AnimationId::ATTACK_2H));
        assert_eq!(swing(WeaponType::Staff), Some(AnimationId::ATTACK_2HL));
        assert_eq!(swing(WeaponType::Fist), Some(AnimationId::ATTACK_UNARMED));
        assert_eq!(
            one_shot("attack_1h", hands(Held::Nothing, Held::Nothing), physical),
            Some(AnimationId::ATTACK_UNARMED),
            "empty hands"
        );
        for (anim, asked) in [
            ("attack_1h", AnimationId::ATTACK_1H),
            ("attack_2h", AnimationId::ATTACK_2H),
        ] {
            assert_eq!(
                one_shot(anim, hands(Held::Unknown, Held::Nothing), physical),
                Some(asked),
                "a weapon the pack does not hold goes by what content asked"
            );
        }

        let shot = |w, school| one_shot("attack_ranged", hands(Held::Nothing, w), school);
        let bow = Held::Is(WeaponType::Bow);
        assert_eq!(shot(bow, physical), Some(AnimationId::ATTACK_BOW));
        assert_eq!(
            shot(Held::Is(WeaponType::Crossbow), physical),
            Some(AnimationId::ATTACK_BOW)
        );
        assert_eq!(
            shot(Held::Is(WeaponType::Gun), physical),
            Some(AnimationId::ATTACK_RIFLE)
        );
        assert_eq!(
            shot(Held::Is(WeaponType::Wand), School::Shadow),
            Some(AnimationId::SPELL_CAST_DIRECTED)
        );
        assert_eq!(
            shot(Held::Nothing, School::Shadow),
            Some(AnimationId::SPELL_CAST_DIRECTED),
            "a caster with no wand"
        );
        assert_eq!(
            shot(Held::Nothing, physical),
            Some(AnimationId::ATTACK_BOW),
            "a hunter with no bow"
        );
    }

    // Spec 10 §3.6, change log 4.0.6: casts hold, channels hold their own row, and a swing holds nothing.
    #[test]
    fn a_cast_holds_a_loop_and_a_swing_does_not() {
        assert_eq!(
            cast_loop("spell_cast_directed"),
            Some(AnimationId::READY_SPELL_DIRECTED)
        );
        assert_eq!(
            cast_loop("spell_cast_omni"),
            Some(AnimationId::READY_SPELL_OMNI)
        );
        assert_eq!(
            cast_loop("spell_channel_directed"),
            Some(AnimationId::CHANNEL_CAST_DIRECTED)
        );
        assert_eq!(
            cast_loop("spell_channel_omni"),
            Some(AnimationId::CHANNEL_CAST_OMNI)
        );
        assert_eq!(cast_loop("attack_ranged"), None);
        assert_eq!(cast_loop("no such row"), None);
        assert_eq!(
            one_shot(
                "no such row",
                hands(Held::Nothing, Held::Nothing),
                School::Fire
            ),
            None
        );
    }

    // Spec 10 §3.6: the rows come from each spec's data, and every spec in the pack lands where a player
    // would put it. A Dps with a swing is melee, however many spells it has.
    #[test]
    fn specs_take_their_stations_from_their_data() {
        let content = db();
        for (spec, station) in [
            ("spec:warrior.protection", Station::Tank),
            ("spec:druid.feral", Station::Tank),
            ("spec:paladin.holy", Station::Healer),
            ("spec:rogue.combat", Station::Melee),
            ("spec:warrior.fury", Station::Melee),
            ("spec:paladin.retribution", Station::Melee),
            ("spec:shaman.enhancement", Station::Melee),
            ("spec:hunter.marksmanship", Station::Ranged),
            ("spec:mage.fire", Station::Ranged),
            ("spec:druid.balance", Station::Ranged),
            ("spec:priest.shadow", Station::Ranged),
            ("spec:warlock.affliction", Station::Ranged),
        ] {
            assert_eq!(station_of(&content, spec), station, "{spec}");
        }
        assert_eq!(station_of(&content, "spec:no.such"), Station::Melee);
    }

    #[test]
    fn a_display_id_says_what_kind_of_weapon_it_is() {
        let content = db();
        let weapons = Weapons::of(&content);
        let staff = content
            .table::<kind::Item>()
            .iter()
            .map(|(_, item)| item)
            .find(|item| item.weapon_type == Some(WeaponType::Staff) && item.display_id != 0)
            .expect("a staff");
        let visual = UnitVisual::Creature {
            display_id: 1,
            held: idle_content::run::HeldWeapons {
                main_hand: Some(staff.display_id),
                off_hand: None,
                ranged: Some(u32::MAX),
            },
        };
        let hands = weapons.hands(&visual);
        assert!(matches!(hands.main, Held::Is(_)), "{hands:?}");
        assert_eq!(hands.ranged, Held::Unknown);
    }
}
