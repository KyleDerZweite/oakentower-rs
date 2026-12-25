//! Structural and domain validation for [`RunRecord`].

use std::collections::{HashMap, HashSet};

use crate::board::{EncounterChoice, NumericTag, validate_board, validate_prng};
use crate::check::{Issue, check_finite, check_observed_finite, check_slot_index};
use crate::fight::FinalState;
use crate::observed::Observed;
use crate::provenance::validate_header;
use crate::run::record::{
    FightReference, FreezeTarget, ItemLocation, ProgressSnapshot, RunAction, RunItem, RunRecord,
    RunState, ShopSnapshot, UseTarget,
};

/// Validates structural and domain invariants of a [`RunRecord`].
///
/// Slugs are not looked up in the catalog.
pub fn validate_run(record: &RunRecord) -> Result<(), Vec<Issue>> {
    let mut issues = Vec::new();

    validate_header(&record.header, &mut issues);

    let start = &record.start;
    if let Observed::Observed(packs) = &start.packs {
        check_slugs("start.packs", packs, &mut issues);
    }
    if let Observed::Observed(choices) = &start.choices {
        check_choices("start.choices", choices, &mut issues);
    }
    validate_prng("start.prng", &start.prng, &mut issues);
    validate_state("start.state", &start.state, &mut issues);

    let mut fight_ids = HashSet::new();
    let mut prev_day = 0;
    for (day_idx, day) in record.days.iter().enumerate() {
        let prefix = format!("days[{day_idx}]");
        if day.day <= prev_day {
            issues.push(Issue::new(
                format!("{prefix}.day"),
                format!(
                    "days must start at 1 or later and increase: previous {prev_day}, current {}",
                    day.day
                ),
            ));
        }
        prev_day = day.day;
        validate_state(&format!("{prefix}.start"), &day.start, &mut issues);

        let mut shop = OpenShop::default();
        for (step_idx, step) in day.steps.iter().enumerate() {
            let step_prefix = format!("{prefix}.steps[{step_idx}]");
            validate_prng(&format!("{step_prefix}.prng"), &step.prng, &mut issues);
            let action_prefix = format!("{step_prefix}.action");
            validate_action(&action_prefix, &step.action, &mut issues);
            shop.apply(&action_prefix, &step.action, &mut issues);
            if let RunAction::Fight { fight } = &step.action
                && !fight_ids.insert(fight.fight_id.as_str())
            {
                issues.push(Issue::new(
                    format!("{action_prefix}.fight.fight_id"),
                    format!("duplicate fight ID {:?}", fight.fight_id),
                ));
            }
            validate_progress(&format!("{step_prefix}.after"), &step.after, &mut issues);
        }
    }

    if let Observed::Observed(final_day) = record.outcome.final_day
        && final_day < prev_day
    {
        issues.push(Issue::new(
            "outcome.final_day",
            format!("final_day ({final_day}) is earlier than the last recorded day ({prev_day})"),
        ));
    }
    validate_state("outcome.state", &record.outcome.state, &mut issues);

    if issues.is_empty() {
        Ok(())
    } else {
        Err(issues)
    }
}

/// Offers that can still be bought on the current day, or `None` when they are unknown.
#[derive(Default)]
struct OpenShop<'a> {
    offers: Option<HashMap<u16, &'a RunItem>>,
}

impl<'a> OpenShop<'a> {
    fn apply(&mut self, prefix: &str, action: &'a RunAction, issues: &mut Vec<Issue>) {
        match action {
            RunAction::ShowShop { shop }
            | RunAction::Reroll {
                shop: Observed::Observed(shop),
                ..
            } => {
                let offers = shop.offers.iter().map(|offer| (offer.index, &offer.item));
                self.offers = Some(offers.collect());
            }
            RunAction::Reroll {
                shop: Observed::Unavailable,
                ..
            } => self.offers = None,
            RunAction::Freeze {
                target: FreezeTarget::Offer { index },
                ..
            } => {
                if let Some(offers) = &self.offers
                    && !offers.contains_key(index)
                {
                    issues.push(missing_offer(format!("{prefix}.target.index"), *index));
                }
            }
            RunAction::Buy {
                offer: Observed::Observed(index),
                item,
                ..
            } => {
                let Some(offers) = &mut self.offers else {
                    return;
                };
                match offers.remove(index) {
                    None => issues.push(missing_offer(format!("{prefix}.offer"), *index)),
                    Some(offered) if (offered.kind, &offered.slug) != (item.kind, &item.slug) => {
                        issues.push(Issue::new(
                            format!("{prefix}.item"),
                            format!(
                                "offer {index} is {:?} {:?}, bought {:?} {:?}",
                                offered.kind, offered.slug, item.kind, item.slug
                            ),
                        ));
                    }
                    Some(_) => {}
                }
            }
            _ => {}
        }
    }
}

fn missing_offer(field: String, index: u16) -> Issue {
    Issue::new(field, format!("the current shop has no offer {index}"))
}

fn validate_action(prefix: &str, action: &RunAction, issues: &mut Vec<Issue>) {
    match action {
        RunAction::ShowShop { shop } => validate_shop(&format!("{prefix}.shop"), shop, issues),
        RunAction::Reroll { cost, shop } => {
            check_not_negative(format!("{prefix}.cost"), *cost, issues);
            if let Observed::Observed(shop) = shop {
                validate_shop(&format!("{prefix}.shop"), shop, issues);
            }
        }
        RunAction::Freeze { .. } => {}
        RunAction::Buy {
            item, price, to, ..
        } => {
            validate_item(&format!("{prefix}.item"), item, issues);
            check_not_negative(format!("{prefix}.price"), *price, issues);
            check_observed_location(&format!("{prefix}.to"), *to, issues);
        }
        RunAction::Sell { item, price, from } => {
            validate_item(&format!("{prefix}.item"), item, issues);
            check_not_negative(format!("{prefix}.price"), *price, issues);
            check_observed_location(&format!("{prefix}.from"), *from, issues);
        }
        RunAction::Train { cost, xp } => {
            check_not_negative(format!("{prefix}.cost"), *cost, issues);
            check_not_negative(format!("{prefix}.xp"), *xp, issues);
        }
        RunAction::Move { item, from, to } => {
            validate_item(&format!("{prefix}.item"), item, issues);
            check_observed_location(&format!("{prefix}.from"), *from, issues);
            check_location(&format!("{prefix}.to"), *to, issues);
        }
        RunAction::Rotate { item, .. } | RunAction::Remove { item } => {
            validate_item(&format!("{prefix}.item"), item, issues);
        }
        RunAction::Merge { sources, result } => {
            if let Observed::Observed(sources) = sources {
                let mut seen = HashSet::new();
                for (idx, id) in sources.iter().enumerate() {
                    if !seen.insert(id) {
                        issues.push(Issue::new(
                            format!("{prefix}.sources[{idx}]"),
                            format!("duplicate instance ID {id}"),
                        ));
                    }
                }
            }
            validate_item(&format!("{prefix}.result"), result, issues);
        }
        RunAction::Use { item, target } => {
            validate_item(&format!("{prefix}.item"), item, issues);
            if let Observed::Observed(UseTarget::Slot { index }) = target {
                check_slot_index(format!("{prefix}.target.index"), *index, issues);
            }
        }
        RunAction::Choose {
            options, picked, ..
        } => {
            if let Observed::Observed(options) = options {
                check_slugs(&format!("{prefix}.options"), options, issues);
            }
            if let Observed::Observed(picked) = picked {
                check_slugs(&format!("{prefix}.picked"), picked, issues);
            }
            if let (Observed::Observed(options), Observed::Observed(picked)) = (options, picked) {
                for (idx, slug) in picked.iter().enumerate() {
                    if !options.contains(slug) {
                        issues.push(Issue::new(
                            format!("{prefix}.picked[{idx}]"),
                            format!("{slug:?} is not one of the options"),
                        ));
                    }
                }
            }
        }
        RunAction::Gain { item, to, .. } => {
            validate_item(&format!("{prefix}.item"), item, issues);
            check_observed_location(&format!("{prefix}.to"), *to, issues);
        }
        RunAction::Fight { fight } => validate_fight_ref(&format!("{prefix}.fight"), fight, issues),
        RunAction::Custom { name, value, .. } => {
            check_slug(format!("{prefix}.name"), name, issues);
            check_observed_finite(format!("{prefix}.value"), *value, issues);
        }
    }
}

fn validate_state(prefix: &str, state: &RunState, issues: &mut Vec<Issue>) {
    validate_progress(&format!("{prefix}.progress"), &state.progress, issues);

    let mut instance_ids = HashSet::new();
    if let Observed::Observed(board) = &state.board {
        let board_prefix = format!("{prefix}.board");
        validate_board(&board_prefix, board, issues);
        if let Observed::Observed(choices) = &board.encounters {
            check_choices(&format!("{board_prefix}.encounters"), choices, issues);
        }
        let mut used_slots = HashSet::new();
        for (idx, item) in board.items.iter().enumerate() {
            let item_prefix = format!("{board_prefix}.items[{idx}]");
            check_slug(format!("{item_prefix}.slug"), &item.slug, issues);
            if !used_slots.insert(item.slot_index) {
                issues.push(Issue::new(
                    format!("{item_prefix}.slot_index"),
                    format!("slot {} holds more than one item", item.slot_index),
                ));
            }
            check_instance_id(&item_prefix, item.instance_id, &mut instance_ids, issues);
        }
    }

    if let Observed::Observed(inventory) = &state.inventory {
        let mut used_indices = HashSet::new();
        for (idx, entry) in inventory.iter().enumerate() {
            let entry_prefix = format!("{prefix}.inventory[{idx}]");
            if let Observed::Observed(index) = entry.index
                && !used_indices.insert(index)
            {
                issues.push(Issue::new(
                    format!("{entry_prefix}.index"),
                    format!("duplicate inventory index {index}"),
                ));
            }
            let item_prefix = format!("{entry_prefix}.item");
            validate_item(&item_prefix, &entry.item, issues);
            if let Observed::Observed(id) = entry.item.instance_id {
                check_instance_id(&item_prefix, id, &mut instance_ids, issues);
            }
        }
    }
}

fn check_instance_id(prefix: &str, id: u64, seen: &mut HashSet<u64>, issues: &mut Vec<Issue>) {
    if !seen.insert(id) {
        issues.push(Issue::new(
            format!("{prefix}.instance_id"),
            format!("duplicate instance ID {id}"),
        ));
    }
}

fn validate_progress(prefix: &str, progress: &ProgressSnapshot, issues: &mut Vec<Issue>) {
    check_observed_finite(format!("{prefix}.gold"), progress.gold, issues);
    check_not_negative(format!("{prefix}.xp"), progress.xp, issues);
    check_not_negative(format!("{prefix}.luck"), progress.luck, issues);
    check_not_negative(
        format!("{prefix}.reroll_cost"),
        progress.reroll_cost,
        issues,
    );
}

fn validate_shop(prefix: &str, shop: &ShopSnapshot, issues: &mut Vec<Issue>) {
    let mut seen = HashSet::new();
    for (idx, offer) in shop.offers.iter().enumerate() {
        let offer_prefix = format!("{prefix}.offers[{idx}]");
        if !seen.insert(offer.index) {
            issues.push(Issue::new(
                format!("{offer_prefix}.index"),
                format!("duplicate offer index {}", offer.index),
            ));
        }
        validate_item(&format!("{offer_prefix}.item"), &offer.item, issues);
        check_not_negative(format!("{offer_prefix}.price"), offer.price, issues);
    }
}

fn validate_item(prefix: &str, item: &RunItem, issues: &mut Vec<Issue>) {
    check_slug(format!("{prefix}.slug"), &item.slug, issues);
    if item.tier == Observed::Observed(0) {
        issues.push(Issue::new(
            format!("{prefix}.tier"),
            "tier must be >= 1, found 0",
        ));
    }
    if let Observed::Observed(stats) = &item.stats {
        for (idx, NumericTag { value, .. }) in stats.iter().enumerate() {
            check_finite(format!("{prefix}.stats[{idx}].value"), *value, issues);
        }
    }
}

fn validate_fight_ref(prefix: &str, fight: &FightReference, issues: &mut Vec<Issue>) {
    check_slug(format!("{prefix}.fight_id"), &fight.fight_id, issues);
    let FinalState {
        player_hp,
        player_shield,
        opponent_hp,
        opponent_shield,
        ..
    } = fight.outcome;
    for (name, value) in [
        ("player_hp", player_hp),
        ("player_shield", player_shield),
        ("opponent_hp", opponent_hp),
        ("opponent_shield", opponent_shield),
    ] {
        check_observed_finite(format!("{prefix}.outcome.{name}"), value, issues);
    }
}

fn check_observed_location(
    prefix: &str,
    location: Observed<ItemLocation>,
    issues: &mut Vec<Issue>,
) {
    if let Observed::Observed(location) = location {
        check_location(prefix, location, issues);
    }
}

fn check_location(prefix: &str, location: ItemLocation, issues: &mut Vec<Issue>) {
    if let ItemLocation::Board { slot } = location {
        check_slot_index(format!("{prefix}.slot"), slot, issues);
    }
}

fn check_not_negative(field: String, value: Observed<f64>, issues: &mut Vec<Issue>) {
    if let Observed::Observed(v) = value
        && v < 0.0
    {
        issues.push(Issue::new(
            field,
            format!("value must be >= 0 and finite, found {v}"),
        ));
    } else {
        check_observed_finite(field, value, issues);
    }
}

fn check_slug(field: String, slug: &str, issues: &mut Vec<Issue>) {
    if slug.trim().is_empty() {
        issues.push(Issue::new(field, "value must not be empty"));
    }
}

fn check_slugs(prefix: &str, slugs: &[String], issues: &mut Vec<Issue>) {
    for (idx, slug) in slugs.iter().enumerate() {
        check_slug(format!("{prefix}[{idx}]"), slug, issues);
    }
}

fn check_choices(prefix: &str, choices: &[EncounterChoice], issues: &mut Vec<Issue>) {
    for (idx, choice) in choices.iter().enumerate() {
        check_slug(format!("{prefix}[{idx}].slug"), &choice.slug, issues);
    }
}
