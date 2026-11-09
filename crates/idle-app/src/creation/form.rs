//! Hero creation's choices as plain data, with no Bevy (spec 10 §3.7, spec 07 §3.2, `[PRES-053]`).
//!
//! A [`Form`] holds one pick of each picker and offers only what content allows from there: the
//! factions that have a race, that faction's races, the race's `allowed_classes`, the class's specs.
//! A pick outside what is offered is refused, and a pick upstream moves the ones below it to the first
//! they offer, so no state of the form names a combination content forbids. The sim checks the command
//! again (`[GUILD-001]`); the form only keeps the screen from offering what it would refuse.
//!
//! Appearance dials step within the race's `appearance_ranges` for the chosen gender (a range of `n`
//! allows `0..n`, and 0 allows only 0, as the sim reads them), and a race or gender change brings each
//! dial back inside its range.

use idle_content::ContentDb;
use idle_content::classes::{ClassDef, SpecDef};
use idle_content::common::Faction;
use idle_content::guild::{AppearanceRanges, RaceDef, is_valid_name};
use idle_content::id::{ClassId, RaceId, SpecId};
use idle_sim::Command;
use idle_sim::state::Appearance;

/// One appearance dial.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Dial {
    Gender,
    Skin,
    Face,
    HairStyle,
    HairColor,
    FacialFeature,
}

impl Dial {
    pub const ALL: [Self; 6] = [
        Self::Gender,
        Self::Skin,
        Self::Face,
        Self::HairStyle,
        Self::HairColor,
        Self::FacialFeature,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Gender => "Gender",
            Self::Skin => "Skin",
            Self::Face => "Face",
            Self::HairStyle => "Hair style",
            Self::HairColor => "Hair colour",
            Self::FacialFeature => "Facial feature",
        }
    }

    /// How many values the race allows for `gender` (`[GUILD-032]`); 0 and 1 both mean only 0.
    pub fn range(self, ranges: &AppearanceRanges, gender: u8) -> u8 {
        let g = ranges.for_gender(gender);
        match self {
            Self::Gender => ranges.gender(),
            Self::Skin => g.skin,
            Self::Face => g.face,
            Self::HairStyle => g.hair_style,
            Self::HairColor => g.hair_color,
            Self::FacialFeature => g.facial_feature,
        }
    }

    pub const fn get(self, appearance: &Appearance) -> u8 {
        match self {
            Self::Gender => appearance.gender,
            Self::Skin => appearance.skin,
            Self::Face => appearance.face,
            Self::HairStyle => appearance.hair_style,
            Self::HairColor => appearance.hair_color,
            Self::FacialFeature => appearance.facial_feature,
        }
    }

    fn set(self, appearance: &mut Appearance, value: u8) {
        let field = match self {
            Self::Gender => &mut appearance.gender,
            Self::Skin => &mut appearance.skin,
            Self::Face => &mut appearance.face,
            Self::HairStyle => &mut appearance.hair_style,
            Self::HairColor => &mut appearance.hair_color,
            Self::FacialFeature => &mut appearance.facial_feature,
        };
        *field = value;
    }
}

/// What a dial shows: its value as the player reads it, and whether it has anything to step to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialView {
    pub dial: Dial,
    pub text: String,
    pub steppable: bool,
}

pub const fn faction_label(faction: Faction) -> &'static str {
    match faction {
        Faction::Alliance => "Alliance",
        Faction::Horde => "Horde",
    }
}

/// Every faction, in the enum's order.
const FACTIONS: [Faction; 2] = [Faction::Alliance, Faction::Horde];

/// The picks, each one content allows given the picks above it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    faction: Faction,
    race: RaceId,
    class: ClassId,
    spec: SpecId,
    name: String,
    /// The name came from the random button, so a race or gender change draws another.
    name_drawn: bool,
    appearance: Appearance,
    /// Moves the random-name button through the list. Not the sim's RNG: no outcome hangs on a name
    /// the player can type over (`[ARCH-040]`).
    draws: u64,
}

impl Form {
    /// The first faction with a playable race, its first race, class and spec, and a random name.
    /// `None` if content has no race with a class that has a spec, which the validator does not allow.
    pub fn new(db: &ContentDb, seed: u64) -> Option<Self> {
        let (faction, race) = FACTIONS
            .iter()
            .find_map(|f| races(db, *f).into_iter().next().map(|r| (*f, r.id.clone())))?;
        let class = classes(db, &race).first()?.id.clone();
        let spec = specs(db, &class).first()?.id.clone();
        let mut form = Self {
            faction,
            race,
            class,
            spec,
            name: String::new(),
            name_drawn: true,
            appearance: Appearance::default(),
            draws: seed,
        };
        form.random_name(db);
        Some(form)
    }

    pub const fn faction(&self) -> Faction {
        self.faction
    }

    pub const fn race(&self) -> &RaceId {
        &self.race
    }

    pub const fn class(&self) -> &ClassId {
        &self.class
    }

    pub const fn spec(&self) -> &SpecId {
        &self.spec
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// What the player typed. It stays through a race or gender change.
    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = name.into();
        self.name_drawn = false;
    }

    pub const fn appearance(&self) -> Appearance {
        self.appearance
    }

    /// What the faction picker offers.
    pub fn factions(db: &ContentDb) -> Vec<Faction> {
        FACTIONS
            .into_iter()
            .filter(|f| !races(db, *f).is_empty())
            .collect()
    }

    /// What the race picker offers now.
    pub fn races<'a>(&self, db: &'a ContentDb) -> Vec<&'a RaceDef> {
        races(db, self.faction)
    }

    /// What the class picker offers now.
    pub fn classes<'a>(&self, db: &'a ContentDb) -> Vec<&'a ClassDef> {
        classes(db, &self.race)
    }

    /// What the spec picker offers now.
    pub fn specs<'a>(&self, db: &'a ContentDb) -> Vec<&'a SpecDef> {
        specs(db, &self.class)
    }

    /// Picks a faction and the first race it offers. `false`, and nothing changed, if it offers none.
    pub fn set_faction(&mut self, db: &ContentDb, faction: Faction) -> bool {
        let Some(race) = races(db, faction).first().map(|r| r.id.clone()) else {
            return false;
        };
        if faction == self.faction {
            return true;
        }
        self.faction = faction;
        self.take_race(db, race)
    }

    /// Picks a race the race picker offers, keeping the class if the race allows it.
    pub fn set_race(&mut self, db: &ContentDb, race: &RaceId) -> bool {
        if !self.races(db).iter().any(|r| &r.id == race) {
            return false;
        }
        self.take_race(db, race.clone())
    }

    fn take_race(&mut self, db: &ContentDb, race: RaceId) -> bool {
        let offered = classes(db, &race);
        let Some(first) = offered.first() else {
            return false;
        };
        let class = if offered.iter().any(|c| c.id == self.class) {
            self.class.clone()
        } else {
            first.id.clone()
        };
        self.race = race;
        self.keep_dials_in_range(db);
        self.take_class(db, class);
        self.redraw_name(db);
        true
    }

    /// Picks a class the class picker offers, keeping the spec's role if the class has one.
    pub fn set_class(&mut self, db: &ContentDb, class: &ClassId) -> bool {
        if !self.classes(db).iter().any(|c| &c.id == class) {
            return false;
        }
        self.take_class(db, class.clone())
    }

    fn take_class(&mut self, db: &ContentDb, class: ClassId) -> bool {
        let offered = specs(db, &class);
        let role = db
            .by_id(&self.class)
            .and_then(|c| c.specs.iter().find(|s| s.id == self.spec))
            .map(|s| s.role);
        let Some(spec) = offered
            .iter()
            .find(|s| Some(s.role) == role)
            .or_else(|| offered.first())
            .map(|s| s.id.clone())
        else {
            return false;
        };
        self.class = class;
        self.spec = spec;
        true
    }

    /// Picks a spec the spec picker offers.
    pub fn set_spec(&mut self, db: &ContentDb, spec: &SpecId) -> bool {
        if !self.specs(db).iter().any(|s| &s.id == spec) {
            return false;
        }
        self.spec = spec.clone();
        true
    }

    fn ranges(&self, db: &ContentDb) -> Option<AppearanceRanges> {
        db.by_id(&self.race).map(|r| r.appearance_ranges.clone())
    }

    /// Brings each dial back inside the race's range for the current gender, the gender first, so a
    /// race or gender with fewer values never leaves a dial past its end.
    fn keep_dials_in_range(&mut self, db: &ContentDb) {
        if let Some(ranges) = self.ranges(db) {
            for dial in Dial::ALL {
                let range = dial.range(&ranges, self.appearance.gender);
                if !allows(range, dial.get(&self.appearance)) {
                    dial.set(&mut self.appearance, 0);
                }
            }
        }
    }

    /// Each dial as the screen shows it.
    pub fn dials(&self, db: &ContentDb) -> Vec<DialView> {
        let ranges = self.ranges(db).unwrap_or_default();
        Dial::ALL
            .into_iter()
            .map(|dial| {
                let range = dial.range(&ranges, self.appearance.gender);
                let value = dial.get(&self.appearance);
                let text = match (dial, value) {
                    (Dial::Gender, 0) => "Male".to_owned(),
                    (Dial::Gender, 1) => "Female".to_owned(),
                    _ => format!("{} of {}", u32::from(value) + 1, range.max(1)),
                };
                DialView {
                    dial,
                    text,
                    steppable: range > 1,
                }
            })
            .collect()
    }

    /// Moves a dial one up (`forward`) or down, wrapping within the race's range for the gender. A
    /// gender change brings the other dials inside the new gender's range and draws a name from its
    /// list, if the name is still one the button drew.
    pub fn step(&mut self, db: &ContentDb, dial: Dial, forward: bool) {
        let gender = self.appearance.gender;
        let range = self.ranges(db).map_or(0, |r| dial.range(&r, gender));
        if range <= 1 {
            return;
        }
        let value = dial.get(&self.appearance);
        let next = if forward {
            (value + 1) % range
        } else {
            (value + range - 1) % range
        };
        dial.set(&mut self.appearance, next);
        if dial == Dial::Gender {
            self.keep_dials_in_range(db);
            self.redraw_name(db);
        }
    }

    /// The name list for the current race and gender: the gender's own, or the first if the race
    /// file has one list (spec 07 §3.4 step 10).
    fn names<'a>(&self, db: &'a ContentDb, gender: u8) -> &'a [String] {
        db.by_id(&self.race)
            .and_then(|race| db.by_id(&race.names))
            .and_then(|names| {
                names
                    .by_gender
                    .get(usize::from(gender))
                    .or_else(|| names.by_gender.first())
            })
            .map_or(&[], Vec::as_slice)
    }

    fn redraw_name(&mut self, db: &ContentDb) {
        if self.name_drawn {
            self.random_name(db);
        }
    }

    /// Puts a name from the race and gender's list in the field, never the one already there unless
    /// the list has only that one.
    pub fn random_name(&mut self, db: &ContentDb) {
        self.name_drawn = true;
        let list = self.names(db, self.appearance.gender);
        let len = list.len() as u64;
        // Empty only if content broke spec 07 §5.1's 40 names; the field then keeps what it has.
        for _ in 0..len {
            self.draws = self
                .draws
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let at = usize::try_from((self.draws >> 33) % len).unwrap_or(0);
            if list[at] != self.name || len == 1 {
                self.name = list[at].clone();
                return;
            }
        }
    }

    /// Why Create cannot be pressed, as the screen says it; `None` when it can (`[GUILD-002]`). The
    /// sim still checks the name and the rest.
    pub fn name_problem(&self, db: &ContentDb) -> Option<String> {
        let rules = &db.tuning().guild.name_rules;
        (!is_valid_name(&self.name, rules)).then(|| {
            format!(
                "A name is {} to {} letters, with at most one ' or - inside it.",
                rules.min, rules.max
            )
        })
    }

    /// The command the Create button issues.
    pub fn command(&self) -> Command {
        Command::CreateHero {
            name: self.name.clone(),
            race: self.race.clone(),
            class: self.class.clone(),
            spec: self.spec.clone(),
            appearance: self.appearance,
        }
    }
}

/// A range of `n` allows `0..n`, and 0 allows only 0 (as `create_hero` reads it).
const fn allows(range: u8, value: u8) -> bool {
    value < range || value == 0
}

/// A faction's races, in content order.
fn races(db: &ContentDb, faction: Faction) -> Vec<&RaceDef> {
    db.table::<idle_content::id::kind::Race>()
        .iter()
        .map(|(_, race)| race)
        .filter(|race| race.faction == faction && !classes(db, &race.id).is_empty())
        .collect()
}

/// A race's allowed classes that content has and that have a spec, in the race's order.
fn classes<'a>(db: &'a ContentDb, race: &RaceId) -> Vec<&'a ClassDef> {
    db.by_id(race).map_or_else(Vec::new, |race| {
        race.allowed_classes
            .iter()
            .filter_map(|class| db.by_id(class))
            .filter(|class| !class.specs.is_empty())
            .collect()
    })
}

/// A class's specs, in content order.
fn specs<'a>(db: &'a ContentDb, class: &ClassId) -> Vec<&'a SpecDef> {
    db.by_id(class)
        .map_or_else(Vec::new, |class| class.specs.iter().collect())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use super::*;
    use crate::session::Session;

    fn db() -> Arc<ContentDb> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        Arc::new(idle_content::load_dir(path).expect("the base pack"))
    }

    /// Every (race, class, spec) content allows.
    fn allowed(db: &ContentDb) -> BTreeSet<(String, String, String)> {
        let mut all = BTreeSet::new();
        for (_, race) in db.table::<idle_content::id::kind::Race>().iter() {
            for class in &race.allowed_classes {
                for spec in db.by_id(class).map_or(&[][..], |c| c.specs.as_slice()) {
                    all.insert((
                        race.id.as_str().to_owned(),
                        class.as_str().to_owned(),
                        spec.id.as_str().to_owned(),
                    ));
                }
            }
        }
        all
    }

    /// Every combination the pickers can reach, by pressing what each one offers.
    fn reachable(db: &ContentDb) -> BTreeSet<(String, String, String)> {
        let mut form = Form::new(db, 1).expect("a form");
        let mut seen = BTreeSet::new();
        for faction in Form::factions(db) {
            assert!(form.set_faction(db, faction));
            let races: Vec<_> = form.races(db).iter().map(|r| r.id.clone()).collect();
            for race in races {
                assert!(form.set_race(db, &race));
                let classes: Vec<_> = form.classes(db).iter().map(|c| c.id.clone()).collect();
                for class in classes {
                    assert!(form.set_class(db, &class));
                    let specs: Vec<_> = form.specs(db).iter().map(|s| s.id.clone()).collect();
                    for spec in specs {
                        assert!(form.set_spec(db, &spec));
                        seen.insert((
                            form.race().as_str().to_owned(),
                            form.class().as_str().to_owned(),
                            form.spec().as_str().to_owned(),
                        ));
                    }
                }
            }
        }
        seen
    }

    // [PRES-053] [GUILD-001] Across all of content, the pickers reach every combination content allows
    // and no other, and the sim takes each one the form builds.
    #[test]
    fn the_pickers_offer_exactly_what_content_allows() {
        let db = db();
        let allowed = allowed(&db);
        assert!(
            allowed.len() > 20,
            "the base pack has many: {}",
            allowed.len()
        );
        assert_eq!(reachable(&db), allowed);

        // Every faction's race shares it, and the sim accepts every combination as the form sends it.
        let mut form = Form::new(&db, 7).expect("a form");
        for (race, class, spec) in &allowed {
            let race = RaceId::new(race).expect("id");
            let faction = db.by_id(&race).expect("race").faction;
            assert!(form.set_faction(&db, faction));
            assert!(form.set_race(&db, &race));
            assert!(form.set_class(&db, &ClassId::new(class).expect("id")));
            assert!(form.set_spec(&db, &SpecId::new(spec).expect("id")));
            assert_eq!(form.name_problem(&db), None, "{}", form.name);
            let mut session = Session::new(db.clone(), 1);
            session
                .apply(form.command())
                .unwrap_or_else(|e| panic!("{race:?} {class} {spec}: {e}"));
        }
    }

    // [PRES-053] A pick the picker does not offer is refused, and nothing moves.
    #[test]
    fn a_pick_content_forbids_is_refused() {
        let db = db();
        let mut form = Form::new(&db, 1).expect("a form");
        assert!(form.set_faction(&db, Faction::Horde));
        let before = form.clone();
        // No Horde race is a human, and no orc is a paladin, mage or priest; a spec of another class.
        assert!(!form.set_race(&db, &RaceId::new("race:human").expect("id")));
        assert!(!form.set_class(&db, &ClassId::new("class:paladin").expect("id")));
        assert!(!form.set_spec(&db, &SpecId::new("spec:priest.holy").expect("id")));
        assert!(!form.set_class(&db, &ClassId::new("class:nonesuch").expect("id")));
        assert_eq!(form, before);
    }

    // [PRES-053] A race change keeps the class where the race allows it, and the role where the class has it.
    #[test]
    fn a_race_change_keeps_what_it_can() {
        let db = db();
        let mut form = Form::new(&db, 1).expect("a form");
        assert!(form.set_faction(&db, Faction::Horde));
        assert!(form.set_race(&db, &RaceId::new("race:tauren").expect("id")));
        assert!(form.set_class(&db, &ClassId::new("class:druid").expect("id")));
        let healer = form
            .specs(&db)
            .iter()
            .find(|s| s.role == idle_content::common::Role::Healer)
            .map(|s| s.id.clone())
            .expect("a healing druid");
        assert!(form.set_spec(&db, &healer));
        // Trolls are no druids: the class moves to the troll's first, keeping a healer if it has one.
        assert!(form.set_race(&db, &RaceId::new("race:troll").expect("id")));
        assert_ne!(form.class().as_str(), "class:druid");
        assert!(form.classes(&db).iter().any(|c| &c.id == form.class()));
        assert!(form.specs(&db).iter().any(|s| &s.id == form.spec()));
        // Tauren are warriors too, and an orc warrior stays a warrior.
        assert!(form.set_race(&db, &RaceId::new("race:orc").expect("id")));
        assert!(form.set_class(&db, &ClassId::new("class:warrior").expect("id")));
        assert!(form.set_race(&db, &RaceId::new("race:tauren").expect("id")));
        assert_eq!(form.class().as_str(), "class:warrior");
    }

    // [GUILD-002] [PRES-053] Each dial stays within its race's range, wrapping at both ends, and a race
    // with a smaller range brings a dial back inside it.
    #[test]
    fn dials_stay_inside_the_race_ranges() {
        let db = db();
        let mut form = Form::new(&db, 1).expect("a form");
        assert!(form.set_faction(&db, Faction::Horde));
        let race = |id: &str| RaceId::new(id).expect("id");
        assert!(form.set_race(&db, &race("race:tauren")));
        // A Tauren man has 19 skins: down from 0 wraps to 18.
        form.step(&db, Dial::Skin, false);
        assert_eq!(form.appearance().skin, 18);
        form.step(&db, Dial::Skin, true);
        assert_eq!(form.appearance().skin, 0);
        for _ in 0..18 {
            form.step(&db, Dial::Skin, false);
        }
        assert_eq!(form.appearance().skin, 1);
        form.step(&db, Dial::Skin, false);
        form.step(&db, Dial::Skin, false);
        assert_eq!(form.appearance().skin, 18);
        assert_eq!(form.dials(&db)[1].text, "19 of 19");
        // [GUILD-032] A Tauren woman has 11: the gender change brings skin 18 back inside.
        form.step(&db, Dial::Gender, true);
        assert_eq!(form.appearance().skin, 0);
        assert_eq!(form.dials(&db)[1].text, "1 of 11");
        form.step(&db, Dial::Skin, false);
        assert_eq!(form.appearance().skin, 10);
        // Trolls have 6.
        assert!(form.set_race(&db, &race("race:troll")));
        assert_eq!(form.appearance().skin, 0);
        let dials = form.dials(&db);
        assert_eq!(dials[0].text, "Female");
        assert_eq!(dials[1].text, "1 of 6");
        form.step(&db, Dial::Gender, true);
        assert_eq!(form.dials(&db)[0].text, "Male");
    }

    // [GUILD-032] [PRES-053] [GUILD-001] Across all of content, for each race and gender, every dial
    // stepped all the way round both ways reaches every value the race's counts for that gender offer
    // (the client's own, per `races.json`), and each makes a hero the sim takes.
    #[test]
    fn every_value_of_each_race_and_gender_is_selectable() {
        let db = db();
        let mut form = Form::new(&db, 1).expect("a form");
        let mut heroes = 0_u32;
        for (_, def) in db.table::<idle_content::id::kind::Race>().iter() {
            assert!(form.set_faction(&db, def.faction));
            assert!(form.set_race(&db, &def.id));
            let ranges = &def.appearance_ranges;
            assert_eq!(ranges.gender(), 2, "{:?}", def.id);
            for gender in 0..ranges.gender() {
                while form.appearance().gender != gender {
                    form.step(&db, Dial::Gender, true);
                }
                for dial in Dial::ALL.into_iter().filter(|d| *d != Dial::Gender) {
                    let range = dial.range(ranges, gender);
                    assert!(range > 0, "{:?} {gender} {dial:?}", def.id);
                    for forward in [true, false] {
                        let mut seen = BTreeSet::new();
                        for _ in 0..range {
                            form.step(&db, dial, forward);
                            assert_eq!(form.appearance().gender, gender);
                            seen.insert(dial.get(&form.appearance()));
                            let mut session = Session::new(db.clone(), 1);
                            session
                                .apply(form.command())
                                .unwrap_or_else(|e| panic!("{:?} {gender} {dial:?}: {e}", def.id));
                            heroes += 1;
                        }
                        let all: BTreeSet<u8> = (0..range).collect();
                        assert_eq!(seen, all, "{:?} {gender} {dial:?}", def.id);
                    }
                }
            }
        }
        // 8 races, both genders, every value of five dials both ways.
        assert!(heroes > 1000, "{heroes}");
    }

    // [GUILD-002] The random name comes from the race's list for the gender, and changes each press.
    #[test]
    fn a_random_name_is_valid_and_new() {
        let db = db();
        let mut form = Form::new(&db, 3).expect("a form");
        assert!(form.set_race(&db, &RaceId::new("race:human").expect("id")));
        let mut names = BTreeSet::new();
        for _ in 0..20 {
            let before = form.name.clone();
            form.random_name(&db);
            assert_ne!(form.name, before);
            assert_eq!(form.name_problem(&db), None, "{}", form.name);
            names.insert(form.name.clone());
        }
        assert!(names.len() > 5, "{names:?}");
        // A drawn name follows the gender; a typed one stays.
        form.step(&db, Dial::Gender, true);
        let list = form.names(&db, 1);
        assert!(list.contains(&form.name), "{}", form.name);
        form.set_name("Typed");
        form.step(&db, Dial::Gender, true);
        assert!(form.set_race(&db, &RaceId::new("race:dwarf").expect("id")));
        assert_eq!(form.name(), "Typed");
        form.set_name("x1");
        assert!(form.name_problem(&db).is_some());
    }
}
