//! Lists what the player can do.

use oakentower_combat::effects::is_directional;
use oakentower_environment::{Action, Pending, Phase, Target, WheelPrize, potions};
use oakentower_model::{ProductKind, SLOT_COUNT};
use oakentower_rng::Well512;

use crate::run::{GameRules, Run, RunAction};

impl Run {
    /// Whether [`Run::apply`] accepts the action.
    pub fn is_legal(&self, action: &RunAction, rules: &GameRules) -> bool {
        if self.check(action, rules).is_err() {
            return false;
        }
        let RunAction::Player(action) = action else {
            return true;
        };
        // A trial on a copy. Which actions are possible never depends on the random stream.
        let mut stream = Well512::seeded(0);
        let mut trial = self.state.clone();
        trial
            .apply(*action, &rules.environment, &mut stream)
            .is_ok()
    }

    /// All legal actions that change something.
    ///
    /// Empty during a fight, which [`RunAction::SettleFight`] ends, and after the run. Items turn
    /// only if their direction matters.
    ///
    /// The player does not choose how a side event ends. The list has every prize of the wheel,
    /// and [`Action::FinishFruitGame`] with nothing hit. The caller puts in the real outcome.
    pub fn legal_actions(&self, rules: &GameRules) -> Vec<RunAction> {
        let mut actions = self.candidates(rules);
        actions.retain(|action| self.is_legal(action, rules));
        actions
    }

    fn candidates(&self, rules: &GameRules) -> Vec<RunAction> {
        let state = &self.state;
        let mut shop = Vec::new();
        for offer in self.shop.iter().flat_map(|shop| shop.offers()) {
            let index = offer.index;
            shop.push(RunAction::TakeOffer { offer: index });
            shop.push(RunAction::Buy { offer: index });
            shop.push(RunAction::SetFrozen {
                offer: index,
                frozen: !offer.frozen,
            });
        }
        let potions = self.potion_shop.iter().flat_map(|shop| shop.offers());
        shop.extend(potions.map(|offer| RunAction::TakePotion { offer: offer.index }));
        shop.extend([
            RunAction::OpenPotionShop,
            RunAction::LeavePotionShop,
            RunAction::OpenShop,
            RunAction::Reroll,
            RunAction::TakeFountain,
        ]);

        let mut player = Vec::new();
        match &state.phase {
            Phase::Fight | Phase::Over(_) => return Vec::new(),
            Phase::Encounter { offered } => {
                for (encounter, id) in offered.iter().enumerate() {
                    let def = rules.environment.encounters.get(id);
                    let options = def.map_or(&[][..], |def| &def.options);
                    for (option, def) in options.iter().enumerate() {
                        let choose = |target| Action::ChooseOption {
                            encounter,
                            option,
                            target,
                        };
                        if def.effects.iter().any(|effect| effect.needs_target()) {
                            player.extend(state.items.iter().map(|item| choose(Some(item.id))));
                        } else {
                            player.push(choose(None));
                        }
                    }
                }
            }
            Phase::Blessing { offered } => {
                let choices = 0..offered.len();
                player.extend(choices.map(|choice| Action::ChooseBlessing { choice }));
            }
            Phase::Shop => player.extend([Action::BuyXp, Action::BuyLevel, Action::LeaveShop]),
        }
        let reward = state.pending.iter().find_map(|pending| match pending {
            Pending::Reward(reward) => Some(reward.offers.len()),
            _ => None,
        });
        player.extend((0..reward.unwrap_or(0)).map(|choice| Action::TakeReward { choice }));
        for pending in &state.pending {
            match pending {
                Pending::FruitGame => player.push(Action::FinishFruitGame {
                    lemons: 0,
                    limes: 0,
                    bombs: 0,
                }),
                Pending::PrizeWheel { .. } => {
                    player.push(Action::LeaveWheel);
                    player.extend(WheelPrize::ALL.map(|prize| Action::SpinWheel { prize }));
                }
                _ => {}
            }
        }
        self.product_actions(&mut player);
        self.item_actions(&mut player);
        shop.extend(player.into_iter().map(RunAction::Player));
        shop
    }

    fn product_actions(&self, actions: &mut Vec<Action>) {
        let state = &self.state;
        for owned in &state.products {
            let product = owned.id;
            if matches!(
                owned.product.kind,
                ProductKind::Chest | ProductKind::Present
            ) {
                actions.extend([Action::Open { product }, Action::SellProduct { product }]);
                continue;
            }
            let Some(effect) = potions::effect_of(&owned.product, state.candies_used) else {
                continue;
            };
            let on = |target| Action::Use { product, target };
            match effect {
                potions::Use::Run(_) | potions::Use::Level | potions::Use::TakeOffer(_) => {
                    actions.push(on(Target::None));
                }
                effect => {
                    actions.extend(state.items.iter().map(|item| on(Target::Item(item.id))));
                    if effect == potions::Use::Ink {
                        actions.extend((0..SLOT_COUNT as u8).map(|slot| on(Target::Slot(slot))));
                    }
                }
            }
        }
    }

    fn item_actions(&self, actions: &mut Vec<Action>) {
        for owned in &self.state.items {
            let (item, state) = (owned.id, &owned.state);
            actions.push(Action::SellItem { item });
            if state.slot.is_some() {
                actions.push(Action::Store { item });
            }
            let slots = (0..SLOT_COUNT as u8).filter(|slot| state.slot != Some(usize::from(*slot)));
            actions.extend(slots.map(|slot| Action::Place { item, slot }));
            if is_directional(&state.slug, state.star) {
                let turns = (0..4).filter(|turns| *turns != state.quarter_turns);
                actions.extend(turns.map(|quarter_turns| Action::Turn {
                    item,
                    quarter_turns,
                }));
            }
        }
    }
}
