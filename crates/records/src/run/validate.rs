//! Structural and domain validation for [`RunRecord`].

use std::collections::{HashMap, HashSet};

use crate::board::{EncounterChoice, NumericTag, validate_board, validate_prng};
use crate::check::{Issue, check_finite, check_observed_finite, check_slot_index};
use crate::fight::FinalState;
use crate::observed::Observed;
use crate::provenance::validate_header;
use crate::run::record::{
    ChoiceValue, DecisionTrace, FightReference, FreezeTarget, ItemChange, ItemLocation,
    ProgressSnapshot, RunAction, RunItem, RunItemKind, RunObjective, RunRecord, RunState,
    ShopOffer, ShopSnapshot, UseTarget,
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
    if let Observed::Observed(objectives) = &start.objectives {
        for (idx, objective) in objectives.iter().enumerate() {
            validate_objective(&format!("start.objectives[{idx}]"), objective, &mut issues);
        }
    }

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
        if let Observed::Observed(teammate) = &day.teammate {
            validate_state(&format!("{prefix}.teammate"), teammate, &mut issues);
        }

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
            if let Observed::Observed(changes) = &step.changes {
                for (idx, change) in changes.iter().enumerate() {
                    validate_change(
                        &format!("{step_prefix}.changes[{idx}]"),
                        change,
                        &mut issues,
                    );
                }
            }
            validate_progress(&format!("{step_prefix}.after"), &step.after, &mut issues);
            if let Observed::Observed(decision) = &step.decision {
                validate_decision(&format!("{step_prefix}.decision"), decision, &mut issues);
            }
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
    if let Observed::Observed(fight) = &record.outcome.post_run_fight {
        validate_fight_ref("outcome.post_run_fight", fight, &mut issues);
        if fight_ids.contains(fight.fight_id.as_str()) {
            issues.push(Issue::new(
                "outcome.post_run_fight.fight_id",
                format!("duplicate fight ID {:?}", fight.fight_id),
            ));
        }
    }

    if issues.is_empty() {
        Ok(())
    } else {
        Err(issues)
    }
}

/// Last observed shop of the current day without the offers already bought.
#[derive(Default)]
struct OpenShop<'a> {
    offers: HashMap<u16, &'a ShopOffer>,
    /// Indices bought since the shop was shown, including offers that were not observed.
    purchased: HashSet<u16>,
    /// Whether an index that is not in `offers` is known to be empty.
    complete: bool,
}

impl<'a> OpenShop<'a> {
    fn show(shop: &'a ShopSnapshot) -> Self {
        Self {
            offers: shop
                .offers
                .iter()
                .map(|offer| (offer.index, offer))
                .collect(),
            purchased: HashSet::new(),
            complete: shop.complete,
        }
    }

    fn apply(&mut self, prefix: &str, action: &'a RunAction, issues: &mut Vec<Issue>) {
        match action {
            RunAction::ShowShop { shop, .. } => *self = Self::show(shop),
            RunAction::Reroll { shop, .. } => {
                *self = match shop {
                    Observed::Observed(shop) => Self::show(shop),
                    Observed::Unavailable => Self::default(),
                };
            }
            // A reroll may have been missed.
            RunAction::Gap { .. } => *self = Self::default(),
            RunAction::Freeze {
                target: FreezeTarget::Offer { index },
                ..
            }
            | RunAction::Use {
                target: Observed::Observed(UseTarget::Offer { index }),
                ..
            }
            | RunAction::Choose {
                target: Observed::Observed(UseTarget::Offer { index }),
                ..
            } => {
                let field = format!("{prefix}.target.index");
                if self.purchased.contains(index) {
                    issues.push(purchased_offer(field, *index));
                } else if self.complete && !self.offers.contains_key(index) {
                    issues.push(missing_offer(field, *index));
                }
            }
            RunAction::Buy {
                offer: Observed::Observed(index),
                item,
                price,
                ..
            } => {
                let field = format!("{prefix}.offer");
                if self.purchased.contains(index) {
                    issues.push(purchased_offer(field, *index));
                    return;
                }
                match self.offers.remove(index) {
                    Some(offer) => check_purchase(prefix, offer, item, *price, issues),
                    None if self.complete => {
                        issues.push(missing_offer(field, *index));
                        return;
                    }
                    // The offer may have been missed.
                    None => {}
                }
                self.purchased.insert(*index);
            }
            _ => {}
        }
    }
}

fn check_purchase(
    prefix: &str,
    offer: &ShopOffer,
    item: &RunItem,
    price: Observed<f64>,
    issues: &mut Vec<Issue>,
) {
    let offered = &offer.item;
    if (offered.kind, &offered.slug) != (item.kind, &item.slug) {
        issues.push(Issue::new(
            format!("{prefix}.item"),
            format!(
                "offer {} is {:?} {:?}, bought {:?} {:?}",
                offer.index, offered.kind, offered.slug, item.kind, item.slug
            ),
        ));
    }
    if let (Observed::Observed(offered), Observed::Observed(bought)) = (offered.tier, item.tier)
        && offered != bought
    {
        issues.push(Issue::new(
            format!("{prefix}.item.tier"),
            format!("offer {} has tier {offered}, bought {bought}", offer.index),
        ));
    }
    if let (Observed::Observed(offered), Observed::Observed(paid)) = (offer.price, price)
        && offered != paid
    {
        issues.push(Issue::new(
            format!("{prefix}.price"),
            format!("offer {} costs {offered}, paid {paid}", offer.index),
        ));
    }
}

fn missing_offer(field: String, index: u16) -> Issue {
    Issue::new(field, format!("the current shop has no offer {index}"))
}

fn purchased_offer(field: String, index: u16) -> Issue {
    Issue::new(
        field,
        format!("offer {index} was already purchased in this shop"),
    )
}

fn validate_objective(prefix: &str, objective: &RunObjective, issues: &mut Vec<Issue>) {
    check_slug(format!("{prefix}.kind"), &objective.kind, issues);
    check_slug(format!("{prefix}.slug"), &objective.slug, issues);
    if let Observed::Observed(tier) = objective.target_tier {
        check_item_tier(format!("{prefix}.target_tier"), tier, issues);
    }
}

fn validate_decision(prefix: &str, decision: &DecisionTrace, issues: &mut Vec<Issue>) {
    check_slug(format!("{prefix}.context"), &decision.context, issues);
    check_not_negative(
        format!("{prefix}.budget_gold"),
        decision.budget_gold,
        issues,
    );
    for (idx, candidate) in decision.candidates.iter().enumerate() {
        let prefix = format!("{prefix}.candidates[{idx}]");
        check_slug(format!("{prefix}.kind"), &candidate.kind, issues);
        if let Observed::Observed(tier) = candidate.tier {
            check_item_tier(format!("{prefix}.tier"), tier, issues);
        }
        check_not_negative(format!("{prefix}.price"), candidate.price, issues);
        check_observed_finite(format!("{prefix}.score"), candidate.score, issues);
    }
}

fn validate_action(prefix: &str, action: &RunAction, issues: &mut Vec<Issue>) {
    match action {
        RunAction::ShowShop { shop, .. } => validate_shop(&format!("{prefix}.shop"), shop, issues),
        RunAction::Reroll { cost, shop, .. } => {
            check_not_negative(format!("{prefix}.cost"), *cost, issues);
            if let Observed::Observed(shop) = shop {
                validate_shop(&format!("{prefix}.shop"), shop, issues);
            }
        }
        RunAction::Freeze { .. } | RunAction::Effect { .. } => {}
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
        RunAction::Merge {
            sources,
            result,
            to,
        } => {
            if let Observed::Observed(sources) = sources {
                if sources.len() < 2 {
                    issues.push(Issue::new(
                        format!("{prefix}.sources"),
                        format!("a merge needs at least 2 copies, found {}", sources.len()),
                    ));
                }
                let mut seen = HashSet::new();
                for (idx, &id) in sources.iter().enumerate() {
                    if id == 0 {
                        issues.push(Issue::new(
                            format!("{prefix}.sources[{idx}]"),
                            "instance ID must not be 0",
                        ));
                    } else if !seen.insert(id) {
                        issues.push(Issue::new(
                            format!("{prefix}.sources[{idx}]"),
                            format!("duplicate instance ID {id}"),
                        ));
                    }
                }
            }
            validate_item(&format!("{prefix}.result"), result, issues);
            // The result may have a new instance ID, so it does not need to be one of the sources.
            if result.instance_id == Observed::Observed(0) {
                issues.push(Issue::new(
                    format!("{prefix}.result.instance_id"),
                    "instance ID must not be 0",
                ));
            }
            check_observed_location(&format!("{prefix}.to"), *to, issues);
        }
        RunAction::Use { item, target } => {
            validate_item(&format!("{prefix}.item"), item, issues);
            check_target(&format!("{prefix}.target"), *target, issues);
        }
        RunAction::Choose {
            options,
            cost,
            target,
            ..
        } => {
            for (idx, option) in options.iter().enumerate() {
                let value_prefix = format!("{prefix}.options[{idx}].value");
                match &option.value {
                    ChoiceValue::Named { slug } => {
                        check_slug(format!("{value_prefix}.slug"), slug, issues);
                    }
                    ChoiceValue::Reward { item } => {
                        validate_item(&format!("{value_prefix}.item"), item, issues);
                    }
                }
            }
            check_not_negative(format!("{prefix}.cost"), *cost, issues);
            check_target(&format!("{prefix}.target"), *target, issues);
        }
        RunAction::Pass {
            item, cost, from, ..
        } => {
            validate_item(&format!("{prefix}.item"), item, issues);
            check_not_negative(format!("{prefix}.cost"), *cost, issues);
            check_observed_location(&format!("{prefix}.from"), *from, issues);
        }
        RunAction::Fight { fight } => validate_fight_ref(&format!("{prefix}.fight"), fight, issues),
        RunAction::Custom { name, value, .. } => {
            check_slug(format!("{prefix}.name"), name, issues);
            check_observed_finite(format!("{prefix}.value"), *value, issues);
        }
        RunAction::Gap { reason, .. } => check_slug(format!("{prefix}.reason"), reason, issues),
    }
}

fn validate_change(prefix: &str, change: &ItemChange, issues: &mut Vec<Issue>) {
    match change {
        ItemChange::Added { item, to } => {
            validate_item(&format!("{prefix}.item"), item, issues);
            check_observed_location(&format!("{prefix}.to"), *to, issues);
        }
        ItemChange::Updated { item } | ItemChange::Removed { item } => {
            validate_item(&format!("{prefix}.item"), item, issues);
        }
        ItemChange::Slot { slot } => {
            check_slot_index(format!("{prefix}.slot.index"), slot.index, issues);
            check_observed_finite(format!("{prefix}.slot.stat"), slot.stat, issues);
            if let Observed::Observed((x, y)) = slot.position {
                check_finite(format!("{prefix}.slot.position.x"), x, issues);
                check_finite(format!("{prefix}.slot.position.y"), y, issues);
            }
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

    if let Observed::Observed(effects) = &state.effects {
        for (idx, effect) in effects.iter().enumerate() {
            let effect_prefix = format!("{prefix}.effects[{idx}]");
            check_slug(format!("{effect_prefix}.source"), &effect.source, issues);
            check_observed_finite(format!("{effect_prefix}.value"), effect.value, issues);
        }
    }
}

fn check_instance_id(prefix: &str, id: u64, seen: &mut HashSet<u64>, issues: &mut Vec<Issue>) {
    if id == 0 || !seen.insert(id) {
        issues.push(Issue::new(
            format!("{prefix}.instance_id"),
            format!("instance ID {id} is 0 or a duplicate"),
        ));
    }
}

fn validate_progress(prefix: &str, progress: &ProgressSnapshot, issues: &mut Vec<Issue>) {
    check_observed_finite(format!("{prefix}.gold"), progress.gold, issues);
    check_observed_finite(format!("{prefix}.income"), progress.income, issues);
    check_not_negative(format!("{prefix}.max_hp"), progress.max_hp, issues);
    check_not_negative(format!("{prefix}.xp"), progress.xp, issues);
    check_not_negative(format!("{prefix}.luck"), progress.luck, issues);
    check_not_negative(
        format!("{prefix}.reroll_cost"),
        progress.reroll_cost,
        issues,
    );
    check_not_negative(format!("{prefix}.pass_cost"), progress.pass_cost, issues);
    if let Observed::Observed(extra) = &progress.extra {
        check_tags(&format!("{prefix}.extra"), extra, issues);
    }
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
    if item.kind == RunItemKind::Item
        && let Observed::Observed(tier) = item.tier
    {
        check_item_tier(format!("{prefix}.tier"), tier, issues);
    }
    if let Observed::Observed(stats) = &item.stats {
        check_tags(&format!("{prefix}.stats"), stats, issues);
    }
}

/// Items have at most 3 stars. The merge level of a chest has no such limit.
fn check_item_tier(field: String, tier: u8, issues: &mut Vec<Issue>) {
    if !(1..=4).contains(&tier) {
        issues.push(Issue::new(
            field,
            format!("tier must be 1 (no stars) to 4 (3 stars), found {tier}"),
        ));
    }
}

fn check_tags(prefix: &str, tags: &[NumericTag], issues: &mut Vec<Issue>) {
    let mut seen = HashSet::new();
    for (idx, tag) in tags.iter().enumerate() {
        check_slug(format!("{prefix}[{idx}].key"), &tag.key, issues);
        if !seen.insert(&tag.key) {
            issues.push(Issue::new(
                format!("{prefix}[{idx}].key"),
                format!("duplicate key {:?}", tag.key),
            ));
        }
        check_finite(format!("{prefix}[{idx}].value"), tag.value, issues);
    }
}

fn validate_fight_ref(prefix: &str, fight: &FightReference, issues: &mut Vec<Issue>) {
    check_slug(format!("{prefix}.fight_id"), &fight.fight_id, issues);
    let FinalState {
        player_hp,
        player_shield,
        opponent_hp,
        opponent_shield,
        ref items,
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

    let mut seen = HashSet::new();
    for (idx, item) in items.iter().enumerate() {
        let item_prefix = format!("{prefix}.outcome.items[{idx}]");
        if !seen.insert((item.side, item.instance_id)) {
            issues.push(Issue::new(
                format!("{item_prefix}.instance_id"),
                format!("duplicate result for item {}", item.instance_id),
            ));
        }
        for (name, value) in [
            ("damage", item.damage),
            ("shield", item.shield),
            ("heal", item.heal),
        ] {
            check_observed_finite(format!("{item_prefix}.{name}"), value, issues);
        }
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

fn check_target(prefix: &str, target: Observed<UseTarget>, issues: &mut Vec<Issue>) {
    if let Observed::Observed(UseTarget::Slot { index }) = target {
        check_slot_index(format!("{prefix}.index"), index, issues);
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
