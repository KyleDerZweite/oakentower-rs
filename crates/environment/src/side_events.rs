//! Fruit game and prize wheel.
//!
//! What the player hits decides the outcome of both, so the caller passes it in.

use oakentower_catalog::{SideEvent, StatChange};
use oakentower_model::{ProductKind, ProductRef};
use oakentower_rng::{Random, draws};

use crate::effects::{Context, Pending};
use crate::state::RunError;

const LEMON_GOLD: i64 = 1;
const LIME_GOLD: i64 = 2;
const BOMB_COST: i64 = 3;

const FIRST_SPIN: i64 = 8;
const NEXT_SPIN: i64 = 3;

/// A prize of the wheel. The chance of each one is not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WheelPrize {
    /// Two Leftover Packages.
    LeftoverPackages,
    PotionOfAppearance,
    Ink,
    /// Two Time Tonics.
    TimeTonics,
    /// 20 gold.
    Gold,
    SpecialPresent,
    Jungleblood,
    /// 10 damage for every owned item.
    Damage,
    RainbowPotion,
    /// An avatar for the profile, which changes nothing in the run.
    Avatar,
    /// 3 multicast for a random owned item, if the profile already has the avatar.
    Multicast,
}

impl WheelPrize {
    pub const ALL: [Self; 11] = [
        Self::LeftoverPackages,
        Self::PotionOfAppearance,
        Self::Ink,
        Self::TimeTonics,
        Self::Gold,
        Self::SpecialPresent,
        Self::Jungleblood,
        Self::Damage,
        Self::RainbowPotion,
        Self::Avatar,
        Self::Multicast,
    ];
}

impl From<SideEvent> for Pending {
    fn from(event: SideEvent) -> Self {
        match event {
            SideEvent::FruitGame => Self::FruitGame,
            SideEvent::PrizeWheel => Self::PrizeWheel { price: FIRST_SPIN },
        }
    }
}

impl<R: Random> Context<'_, R> {
    /// Pays out the fruit game. Each bomb takes 3 gold, or nothing if the player has less.
    pub fn finish_fruit_game(
        &mut self,
        lemons: u16,
        limes: u16,
        bombs: u16,
    ) -> Result<(), RunError> {
        let pending = &mut self.state.pending;
        let index = pending.iter().position(|p| *p == Pending::FruitGame);
        pending.remove(index.ok_or(RunError::NoSuchOption)?);
        self.state.gold += i64::from(lemons) * LEMON_GOLD + i64::from(limes) * LIME_GOLD;
        let affordable = self.state.gold.max(0) / BOMB_COST;
        self.state.gold -= i64::from(bombs).min(affordable) * BOMB_COST;
        Ok(())
    }

    /// Pays for a spin and gives its prize. Only [`WheelPrize::Multicast`] draws, 2 words.
    pub fn spin_wheel(&mut self, prize: WheelPrize) -> Result<(), RunError> {
        let mut pending = self.state.pending.iter_mut();
        let price = pending.find_map(|pending| match pending {
            Pending::PrizeWheel { price } => Some(price),
            _ => None,
        });
        let price = price.ok_or(RunError::NoSuchOption)?;
        let cost = *price;
        *price += NEXT_SPIN;
        self.state.pay(cost)?;

        let present = |id| ProductRef::new(ProductKind::Present, id);
        let (product, count) = match prize {
            WheelPrize::LeftoverPackages => (present("leftover_package"), 2),
            WheelPrize::PotionOfAppearance => (ProductRef::potion("potion_of_appearance"), 1),
            WheelPrize::Ink => (ProductRef::potion("ink"), 1),
            WheelPrize::TimeTonics => (ProductRef::potion("time_tonic"), 2),
            WheelPrize::SpecialPresent => (present("special_present"), 1),
            WheelPrize::Jungleblood => (ProductRef::potion("jungleblood"), 1),
            WheelPrize::RainbowPotion => (ProductRef::potion("rainbow_potion"), 1),
            WheelPrize::Gold => {
                self.state.gold += 20;
                return Ok(());
            }
            WheelPrize::Damage => {
                let stats = StatChange {
                    damage: 10.0,
                    ..StatChange::default()
                };
                self.state.change_all(&stats, &[], self.rules);
                return Ok(());
            }
            WheelPrize::Avatar => return Ok(()),
            WheelPrize::Multicast => {
                if let Some(last) = self.state.items.len().checked_sub(1) {
                    let pick = draws::int_up_to(self.rng, last as i64) as usize;
                    self.state.items[pick].state.stats.multicast += 3.0;
                }
                return Ok(());
            }
        };
        for _ in 0..count {
            self.state.add_product(product.clone());
        }
        Ok(())
    }

    pub fn leave_wheel(&mut self) -> Result<(), RunError> {
        let pending = &mut self.state.pending;
        let index = pending
            .iter()
            .position(|p| matches!(p, Pending::PrizeWheel { .. }));
        pending.remove(index.ok_or(RunError::NoSuchOption)?);
        Ok(())
    }
}
