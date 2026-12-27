//! Estimates the day of a run from the values of a build code, which does not contain it.

use crate::ApiError;
use oakentower_build::{Build, Warning};
use oakentower_catalog::{Catalog, EncounterOption, RunEffect, RunStat, TypedEncounterCatalog};
use oakentower_environment::economy::{MAX_LIVES, START_LIVES, WIN_TROPHIES, lives_lost};
use std::collections::{BTreeMap, BTreeSet};

/// What a player can have at one moment of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Values {
    trophies: u8,
    lives: u8,
    revived: bool,
}

impl Values {
    fn after_win(self) -> Self {
        Self {
            trophies: self.trophies + 1,
            ..self
        }
    }

    fn after_loss(self, day: u16) -> Self {
        Self {
            lives: self.lives.saturating_sub(lives_lost(day)),
            ..self
        }
    }

    fn is_over(self) -> bool {
        self.trophies >= WIN_TROPHIES || (self.lives == 0 && self.revived)
    }
}

/// The rules of the encounters that matter for the day.
#[derive(Debug, Clone)]
pub(crate) struct RunDays {
    /// Days on which every run gets an encounter.
    encounter_days: BTreeSet<u16>,
    /// Lives by the choice that gives them.
    extra_lives: BTreeMap<String, u8>,
    /// Lives after the revival.
    revival_lives: u8,
}

impl RunDays {
    pub fn new(catalog: &Catalog) -> Result<Self, ApiError> {
        let encounters = TypedEncounterCatalog::from_catalog(catalog)?;
        let defs = || encounters.iter().map(|(_, def)| def);
        let options = || defs().flat_map(|def| &def.options);
        let extra_lives = |option: &EncounterOption| {
            let lives = option.effects.iter().find_map(|effect| match effect {
                RunEffect::Add {
                    stat: RunStat::Lives,
                    amount,
                } => u8::try_from(*amount).ok(),
                _ => None,
            })?;
            Some((option.locale_key.clone(), lives))
        };
        let revival =
            options()
                .flat_map(|option| &option.effects)
                .find_map(|effect| match effect {
                    RunEffect::SetLives { amount } => Some(*amount),
                    _ => None,
                });
        Ok(Self {
            encounter_days: defs().filter_map(|def| Some(def.schedule?.day)).collect(),
            extra_lives: options().filter_map(extra_lives).collect(),
            revival_lives: revival.unwrap_or_default(),
        })
    }

    /// The most likely day, or `None` if the code lacks a value or fits no day.
    ///
    /// This is the middle of the possible days, and the later one of two in the middle. The
    /// comparison with other choices is in `docs/internals/13_build_codes.md`.
    pub fn estimate(&self, build: &Build, warnings: &[Warning]) -> Option<u16> {
        let days = self.possible(build, warnings)?;
        days.get(days.len() / 2).copied()
    }

    /// Every day that fits the code, in order.
    fn possible(&self, build: &Build, warnings: &[Warning]) -> Option<Vec<u16>> {
        let copied = Values {
            trophies: build.run.trophies?.try_into().ok()?,
            lives: build.run.lives?.try_into().ok()?,
            revived: build.run.revived?,
        };
        let first = build.choices.keys().copied();
        let first = first.chain(unknown_choices(warnings)).max().unwrap_or(1);
        // After a revival, the next encounter can come one day later.
        let next = self.encounter_days.iter().find(|day| **day > first);
        let last = next.map_or(u16::MAX, |day| day - 1 + u16::from(copied.revived));

        let mut days = Vec::new();
        let mut mornings = BTreeSet::from([Values {
            trophies: 0,
            lives: START_LIVES,
            revived: false,
        }]);
        // Every fight brings the end of a run closer, so no morning is left at some point.
        for day in 1..=last {
            if mornings.is_empty() {
                break;
            }
            let mut fits = mornings.contains(&copied);
            let mut next_mornings = BTreeSet::new();
            for morning in mornings {
                let shop = self.after_encounters(morning, day, build);
                fits |= shop == copied;
                for evening in [shop.after_win(), shop.after_loss(day)] {
                    if evening.is_over() {
                        // No next day follows, so the code still belongs to this one.
                        fits |= evening == copied;
                    } else {
                        next_mornings.insert(evening);
                    }
                }
            }
            if fits && day >= first {
                days.push(day);
            }
            mornings = next_mornings;
        }
        Some(days)
    }

    fn after_encounters(&self, mut values: Values, day: u16, build: &Build) -> Values {
        if values.lives == 0 {
            values.lives = self.revival_lives;
            values.revived = true;
        }
        let choice = build.choices.get(&day);
        if let Some(extra) = choice.and_then(|choice| self.extra_lives.get(choice)) {
            values.lives = (values.lives + extra).min(MAX_LIVES);
        }
        values
    }
}

/// Days of choices with an unknown name. They are not in the build but still show the day.
fn unknown_choices(warnings: &[Warning]) -> impl Iterator<Item = u16> {
    warnings.iter().filter_map(|warning| match warning {
        Warning::UnknownName { field, .. } => field.strip_prefix("encounters.")?.parse().ok(),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use oakentower_build::decode;
    use std::sync::LazyLock;

    static DAYS: LazyLock<RunDays> =
        LazyLock::new(|| RunDays::new(&Catalog::load_default().unwrap()).unwrap());

    /// File and position of each code with its build and possible days.
    fn codes() -> Vec<(u16, usize, Build, Vec<u16>)> {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/build-codes");
        let read = |day: u16| {
            let text = std::fs::read_to_string(format!("{dir}/{day:02}.json")).unwrap();
            let codes: Vec<String> = serde_json::from_str(&text).unwrap();
            codes.into_iter().enumerate().map(move |(position, code)| {
                let decoded = decode(&code).unwrap();
                let days = DAYS.possible(&decoded.build, &decoded.warnings).unwrap();
                (day, position, decoded.build, days)
            })
        };
        (1..=16).flat_map(read).collect()
    }

    /// The other codes were generated. See the README next to them.
    fn is_copied(day: u16, position: usize) -> bool {
        day >= 10 || position == 0
    }

    fn copied(day: u16, position: usize) -> Build {
        let mut codes = codes().into_iter();
        let code = codes.find(|code| (code.0, code.1) == (day, position));
        code.unwrap().2
    }

    /// Compares ways to choose among the possible days on the codes copied from the game.
    #[test]
    fn the_later_middle_day_is_the_best_choice_for_copied_codes() {
        type Choice = fn(&[u16]) -> u16;
        let choices: [(&str, Choice, [usize; 3]); 4] = [
            ("first", |days| days[0], [10, 9, 9]),
            ("last", |days| days[days.len() - 1], [13, 14, 1]),
            (
                "earlier middle",
                |days| days[(days.len() - 1) / 2],
                [14, 12, 2],
            ),
            ("later middle", |days| days[days.len() / 2], [21, 7, 0]),
        ];
        let copied: Vec<_> = codes()
            .into_iter()
            .filter(|(day, position, ..)| is_copied(*day, *position))
            .collect();
        assert_eq!(copied.len(), 28);
        for (name, choose, expected) in choices {
            let mut off_by = [0; 3];
            for (day, _, _, days) in &copied {
                off_by[usize::from(choose(days).abs_diff(*day))] += 1;
            }
            assert_eq!(off_by, expected, "{name}");
        }
        let possible = copied.iter().filter(|(day, _, _, days)| days.contains(day));
        assert_eq!(possible.count(), 25);
        assert!(copied.iter().all(|(.., days)| days.len() <= 4));
    }

    #[test]
    fn a_finished_run_stays_on_its_last_day() {
        // Ten wins in a row.
        let build = copied(10, 2);
        assert_eq!(DAYS.possible(&build, &[]), Some(vec![10]));
    }

    #[test]
    fn encounters_come_one_day_later_after_a_revival() {
        // The encounter of day 11 is missing, but the code still fits that day.
        let build = copied(10, 1);
        assert_eq!(DAYS.possible(&build, &[]), Some(vec![9, 10, 11]));
    }

    #[test]
    fn lives_can_be_out_before_the_revival() {
        let mut build = copied(7, 0);
        // Losses on days 1 to 6, without a win.
        (build.run.trophies, build.run.lives) = (Some(0), Some(0));
        assert_eq!(DAYS.estimate(&build, &[]), Some(7));
    }

    #[test]
    fn a_choice_with_an_unknown_name_still_shows_the_day() {
        let mut build = copied(11, 0);
        build.choices.remove(&11);
        assert_eq!(DAYS.estimate(&build, &[]), Some(10));
        let warning = Warning::UnknownName {
            field: "encounters.11".to_owned(),
            name: "new".to_owned(),
        };
        assert_eq!(DAYS.estimate(&build, &[warning]), Some(11));
    }

    #[test]
    fn codes_that_fit_no_day_have_no_estimate() {
        let build = copied(9, 0);
        let changes: [fn(&mut Build); 7] = [
            |build| build.run.trophies = None,
            |build| build.run.lives = None,
            |build| build.run.revived = None,
            |build| build.run.trophies = Some(11),
            |build| build.run.lives = Some(11),
            |build| build.run.lives = Some(u16::MAX),
            |build| build.choices = BTreeMap::from([(u16::MAX, "cleric1".to_owned())]),
        ];
        for (index, change) in changes.into_iter().enumerate() {
            let mut build = build.clone();
            change(&mut build);
            assert_eq!(DAYS.estimate(&build, &[]), None, "{index}");
        }
    }
}
