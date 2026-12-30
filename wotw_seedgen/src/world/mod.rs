mod graph_ref;
mod is_met;
mod reached;
#[cfg(test)]
pub(crate) mod tests;

use arrayvec::ArrayVec;
pub(crate) use graph_ref::GraphRef;
pub(crate) use is_met::{Missing, MissingWeaponKind};
pub(crate) use reached::{
    ConnectionIndex, ConnectionOrRefill, ConnectionRequirement, ConnectionRequirementPartial,
    ReachStateFails,
};
use wotw_seedgen_log_capture::{LogCapture, NO_LOG_CAPTURE};

use std::{
    fmt::{self, Display},
    mem,
};

use crate::{
    logical_difficulty::{LogicalDifficulty, SHIELD_WEAPONS},
    orb_variants,
    orbs::{OrbVariants, Orbs},
    perf_data::PerfData,
};
use reached::Reach;
use wotw_seedgen_data::{
    assets::UberStateValue,
    logic_language::output::{Graph, RefillValue},
    seed_language::{
        output::{CommandsOutput, UberStateEventBindings},
        simulate::{Simulation, SimulationCache, Snapshot, UberStates, WorldState},
    },
    Difficulty, Shard, Skill, Teleporter, UberIdentifier, WeaponUpgrade, WorldSettings,
};

// TODO design interfaces instead of spamming pub(crate)?
#[derive(Debug)]
pub struct World<'graph, 'settings, 'perf, 'log> {
    pub(crate) graph: &'graph Graph,
    pub(crate) spawn: usize,
    pub(crate) settings: &'settings WorldSettings,
    pub(crate) reach: Reach<'graph>,
    state: SimulationCache<WorldState>,
    reach_update_state: ReachUpdateState,
    perf_data: Option<&'perf PerfData<'graph>>,
    pub(crate) log_capture: &'log LogCapture,
}

#[derive(Debug)]
enum ReachUpdateState {
    Idle,
    Updating,
    PendingOrbReset,
}

impl<'graph, 'settings, 'perf, 'log> World<'graph, 'settings, 'perf, 'log> {
    /// Creates a new world with the given [`Graph`] and [`WorldSettings`]
    ///
    /// It will not start tracking reached locations until you [`World::traverse_spawn`]
    pub fn new(
        graph: &'graph Graph,
        spawn: usize,
        settings: &'settings WorldSettings,
        uber_states: UberStates,
        event_bindings: &mut UberStateEventBindings,
    ) -> Self {
        Self {
            state: SimulationCache::new(WorldState::new(uber_states, event_bindings)),
            graph,
            spawn,
            settings,
            reach_update_state: ReachUpdateState::Idle,
            reach: Reach::new(graph),
            perf_data: None,
            log_capture: &NO_LOG_CAPTURE,
        }
    }

    pub fn with_perf_data(mut self, perf_data: Option<&'perf PerfData<'graph>>) -> Self {
        self.perf_data = perf_data;
        self
    }

    pub fn with_log_capture(mut self, log_capture: &'log LogCapture) -> Self {
        self.log_capture = log_capture;
        self
    }

    // TODO there are progressions where the requirements is a pure "Impossible". Are we not optimizing those away?
    // TODO it seems like we are returning progressions to nodes that are already reached. Maybe we have to filter that in post since they
    // may have been reached after initially encountering the unmet requirement? This is common for teleporters

    /// Returns the maximum life and energy
    pub fn max_orbs(&self) -> Orbs {
        Orbs {
            life: self.max_life(),
            energy: self.max_energy(),
        }
    }

    pub fn cap_life<const CHECKPOINT: bool>(&self, orbs: &mut Orbs) {
        // checkpoints don't refill life given by the Vitality shard
        let max_life = if CHECKPOINT {
            self.base_max_life()
        } else {
            self.max_life()
        };

        // TODO helpers for combined setting and inventory checks?
        if !CHECKPOINT && self.settings.difficulty.overflow() && self.shard(Shard::Overflow) {
            if orbs.life > max_life {
                let overflow_energy = (orbs.life - max_life) / 10.;
                orbs.energy = f32::min(orbs.energy + overflow_energy, self.max_energy());
                orbs.life = max_life;
            }
        } else {
            orbs.life = f32::min(orbs.life, max_life);
        }

        debug_assert!(orbs.life <= max_life);
    }

    pub fn cap_energy<const CHECKPOINT: bool>(&self, orbs: &mut Orbs) {
        // checkpoints do refill energy from the Energy shard
        let max_energy = self.max_energy();

        if !CHECKPOINT && self.settings.difficulty.overflow() && self.shard(Shard::Overflow) {
            if orbs.energy > max_energy {
                let overflow_life = (orbs.energy - max_energy) * 10.;
                orbs.life = f32::min(orbs.life + overflow_life, self.max_life());
                orbs.energy = max_energy;
            }
        } else {
            orbs.energy = f32::min(orbs.energy, max_energy);
        }

        debug_assert!(orbs.energy <= max_energy);
    }

    /// Reduces the [`Orbs`] to the maximum life and energy of this `World` if they exceed it
    ///
    /// This follows the in-game rules when adding life or energy to the in-game player
    ///
    /// # Examples
    ///
    /// ```
    /// # use wotw_seedgen::World;
    /// # use wotw_seedgen_data::seed_language::{output::UberStateEventBindings, simulate::UberStates};
    /// # use wotw_seedgen_data::logic_language::output::Graph;
    /// # use wotw_seedgen_data::assets::{KnownAssetFileAccess, Pickups, States, TEST_ASSETS};
    /// use wotw_seedgen::data::WorldSettings;
    /// use wotw_seedgen::orbs::Orbs;
    ///
    /// # let graph = Graph::empty();
    /// # let spawn = 0;
    /// # let uber_states = TEST_ASSETS.uber_states.clone();
    /// # let mut event_bindings = UberStateEventBindings::default();
    /// let world_settings = WorldSettings::default();
    /// let world = World::new(&graph, spawn, &world_settings, uber_states, &mut event_bindings);
    ///
    /// let mut orbs = Orbs { life: 90.0, energy: 5.0 };
    /// world.cap_orbs::<false>(&mut orbs);
    /// assert_eq!(orbs, world.max_orbs());
    /// ```
    ///
    /// `CHECKPOINT` represents whether the Orbs are a result of the player respawning on a checkpoint, in which case special rules apply
    ///
    /// ```
    /// # use wotw_seedgen::World;
    /// # use wotw_seedgen_data::seed_language::{output::CommandsOutput, simulate::UberStates};
    /// # use wotw_seedgen_data::logic_language::output::Graph;
    /// # use wotw_seedgen_data::assets::{KnownAssetFileAccess, Pickups, States, TEST_ASSETS};
    /// use wotw_seedgen::data::{seed_language::simulate::Simulation, Difficulty, Shard, WorldSettings};
    /// use wotw_seedgen::orbs::Orbs;
    ///
    /// # let graph = Graph::empty();
    /// # let spawn = 0;
    /// # let uber_states = TEST_ASSETS.uber_states.clone();
    /// # let mut output = CommandsOutput::NONE;
    /// let mut world_settings = WorldSettings::default();
    /// world_settings.difficulty = Difficulty::Gorlek;
    /// let mut world = World::new(&graph, spawn, &world_settings, uber_states, &mut output.event_bindings.uber_state);
    /// world.store_shard(Shard::Vitality, true, &output);
    ///
    /// let mut orbs = Orbs { life: 90.0, energy: 1.0 };
    /// world.cap_orbs::<false>(&mut orbs);
    /// assert_eq!(orbs, Orbs { life: 40.0, energy: 1.0 });
    ///
    /// world.cap_orbs::<true>(&mut orbs);
    /// assert_eq!(orbs, Orbs { life: 30.0, energy: 1.0 });
    /// ```
    // TODO this didn't end up being used much, maybe it should be used more to have the overflow check?
    pub fn cap_orbs<const CHECKPOINT: bool>(&self, orbs: &mut Orbs) {
        self.cap_life::<CHECKPOINT>(orbs);
        self.cap_energy::<CHECKPOINT>(orbs);
    }

    /// Returns the [`Orbs`] after respawning on a checkpoint
    ///
    /// This follows the in-game rules when respawning on a checkpoint
    ///
    /// # Examples
    ///
    /// ```
    /// # use wotw_seedgen::World;
    /// # use wotw_seedgen_data::seed_language::{output::CommandsOutput, simulate::UberStates};
    /// # use wotw_seedgen_data::logic_language::output::Graph;
    /// # use wotw_seedgen_data::assets::{KnownAssetFileAccess, Pickups, States, TEST_ASSETS};
    /// use wotw_seedgen::data::{seed_language::simulate::Simulation, WorldSettings};
    /// use wotw_seedgen::orbs::Orbs;
    ///
    /// # let graph = Graph::empty();
    /// # let spawn = 0;
    /// # let uber_states = TEST_ASSETS.uber_states.clone();
    /// # let mut output = CommandsOutput::NONE;
    /// let world_settings = WorldSettings::default();
    /// let mut world = World::new(&graph, spawn, &world_settings, uber_states, &mut output.event_bindings.uber_state);
    /// assert_eq!(world.max_orbs(), Orbs { life: 30.0, energy: 3.0 });
    /// assert_eq!(world.checkpoint_orbs(), Orbs { life: 30.0, energy: 1.0 });
    ///
    /// world.add_base_max_life(110, &output);
    /// world.add_base_max_energy(12., &output);
    /// assert_eq!(world.max_orbs(), Orbs { life: 140.0, energy: 15.0 });
    /// assert_eq!(world.checkpoint_orbs(), Orbs { life: 42.0, energy: 3.0 });
    /// ```
    pub fn checkpoint_orbs(&self) -> Orbs {
        let mut orbs = Orbs {
            life: f32::max((self.max_life() * 0.3).ceil(), 40.0),
            energy: f32::max((self.max_energy() * 0.2).ceil(), 1.0),
        };

        self.cap_orbs::<true>(&mut orbs);

        orbs
    }

    /// Returns how many life orbs plants will drop
    ///
    /// This follows the in-game rules when opening a life plant
    ///
    /// # Examples
    ///
    /// ```
    /// # use wotw_seedgen::World;
    /// # use wotw_seedgen_data::seed_language::{output::CommandsOutput, simulate::UberStates};
    /// # use wotw_seedgen_data::logic_language::output::Graph;
    /// # use wotw_seedgen_data::assets::{KnownAssetFileAccess, Pickups, States, TEST_ASSETS};
    /// use wotw_seedgen::data::{seed_language::simulate::Simulation, WorldSettings};
    ///
    /// # let graph = Graph::empty();
    /// # let spawn = 0;
    /// # let uber_states = TEST_ASSETS.uber_states.clone();
    /// # let mut output = CommandsOutput::NONE;
    /// let world_settings = WorldSettings::default();
    /// let mut world = World::new(&graph, spawn, &world_settings, uber_states, &mut output.event_bindings.uber_state);
    /// assert_eq!(world.life_plant_drops(), 1.0);
    ///
    /// world.add_base_max_life(40, &output);
    /// assert_eq!(world.life_plant_drops(), 2.0);
    ///
    /// world.add_base_max_life(90, &output);
    /// assert_eq!(world.life_plant_drops(), 5.0);
    /// ```
    pub fn life_plant_drops(&self) -> f32 {
        let value = self.max_life() / 30.0;
        // the game rounds to even
        #[allow(
            clippy::cast_sign_loss,
            clippy::cast_possible_truncation,
            clippy::float_cmp
        )]
        if value % 1. == 0.5 && (value as u8).is_multiple_of(2) {
            value.floor()
        } else {
            value.round()
        }
    }

    /// Replenish life, but don't exceed the player's maximum life
    pub fn heal(&self, orbs: &mut Orbs, amount: f32) {
        orbs.life += amount;
        self.cap_life::<false>(orbs);
    }

    /// Replenish energy, but don't exceed the player's maximum energy
    pub fn recharge(&self, orbs: &mut Orbs, amount: f32) {
        orbs.energy += amount;
        self.cap_energy::<false>(orbs);
    }

    /// Apply the refill from a [`RefillValue`] to a set of [`OrbVariants`]
    pub(crate) fn refill(&self, refill: RefillValue, orb_variants: &mut OrbVariants) {
        debug_assert!(!orb_variants.is_empty());

        match refill {
            RefillValue::Full => *orb_variants = orb_variants![self.max_orbs()],
            RefillValue::Checkpoint => {
                let checkpoint_orbs = self.checkpoint_orbs();

                for orbs in orb_variants {
                    orbs.life = f32::max(orbs.life, checkpoint_orbs.life);
                    orbs.energy = f32::max(orbs.energy, checkpoint_orbs.energy);
                }
            }
            RefillValue::Life(amount) => {
                let amount = amount * self.life_plant_drops();

                for orbs in orb_variants {
                    self.heal(orbs, amount);
                }
            }
            RefillValue::Energy(amount) => {
                for orbs in orb_variants {
                    self.recharge(orbs, amount);
                }
            }
        }
    }

    pub fn damage_mod(&self, flying_target: bool, bow: bool) -> f32 {
        let mut damage_mod = 1.0;

        // These all don't account for Spirit Shard upgrades
        if self.settings.difficulty.damage_buffs() {
            if self.skill(Skill::GladesAncestralLight) {
                damage_mod += 0.25;
            }
            if self.skill(Skill::MarshAncestralLight) {
                damage_mod += 0.25;
            }

            let mut slots = self.shard_slots();
            let mut splinter = false;

            if flying_target && slots > 0 && self.shard(Shard::Wingclip) {
                damage_mod += 1.0;
                slots -= 1;
            }

            if slots > 0 && bow && self.shard(Shard::Splinter) {
                splinter = true;
                slots -= 1;
            }

            // TODO not necessarily the best pick depending on spirit light
            if slots > 0 && self.shard(Shard::SpiritSurge) {
                damage_mod += self.spirit_light().min(3000) as f32 * 0.00005;
                slots -= 1;
            }

            if slots > 0 && self.shard(Shard::LastStand) {
                damage_mod += 0.2;
                slots -= 1;
            }

            if slots > 0 && self.shard(Shard::Reckless) {
                damage_mod += 0.15;
                slots -= 1;
            }

            if slots > 0 && self.shard(Shard::Lifeforce) {
                damage_mod += 0.1;
                slots -= 1;
            }

            if slots > 0 && self.shard(Shard::Finesse) {
                damage_mod += 0.05;
            }

            if splinter {
                // Splinter stacks multiplicatively where other buffs stack additively
                damage_mod *= 1.5;
            }
        }

        damage_mod
    }

    pub fn defense_mod(&self) -> f32 {
        let mut defense_mod = 1.;

        if self.settings.difficulty.resilience() && self.shard(Shard::Resilience) {
            defense_mod *= 0.9;
        }

        if self.settings.game_difficulties.hard {
            defense_mod *= 2.0;
        }

        defense_mod
    }

    pub fn energy_mod(&self) -> f32 {
        let mut energy_mod = 1.0;

        if self.settings.difficulty < Difficulty::Unsafe {
            energy_mod *= 2.0;
        } else if self.shard(Shard::Overcharge) {
            energy_mod *= 0.5;
        }

        energy_mod
    }

    pub fn use_cost(&self, skill: Skill) -> f32 {
        skill.energy_cost() * self.energy_mod()
    }

    pub fn destroy_cost<const TARGET_IS_WALL: bool>(
        &self,
        target_health: f32,
        flying_target: bool,
    ) -> Option<f32> {
        // TODO don't repeatedly search the weapon if nothing changed?
        let mut weapons = self.owned_weapons::<TARGET_IS_WALL>().peekable();

        if weapons.peek()?.energy_cost() == 0.0 {
            Some(0.0)
        } else {
            self.destroy_cost_with_any_of(weapons, target_health, flying_target)
        }
    }

    pub fn destroy_cost_ranged(&self, target_health: f32, flying_target: bool) -> Option<f32> {
        self.destroy_cost_with_any_of(self.owned_ranged_weapons(), target_health, flying_target)
    }

    pub fn destroy_cost_with(&self, target_health: f32, weapon: Skill, flying_target: bool) -> f32 {
        let (damage, cost) = self.weapon_stats(weapon, flying_target);
        (target_health / damage).ceil() * cost
    }

    /// Returns the energy required to destroy the target with the given combination of weapons, or `None` if `weapons` is empty
    ///
    /// We optimize based on the assumption that `weapons` has energy-less weapons in front
    fn destroy_cost_with_any_of<I: Iterator<Item = Skill>>(
        &self,
        weapons: I,
        mut target_health: f32,
        flying_target: bool,
    ) -> Option<f32> {
        let mut weapon_stats = ArrayVec::<_, 9>::new();
        let mut best_dpe = ((0., 0.), 0.);

        for weapon in weapons {
            let (damage, cost) = self.weapon_stats(weapon, flying_target);

            let dpe = damage / cost;
            if dpe > best_dpe.1 {
                best_dpe = ((damage, cost), dpe);
            }

            weapon_stats.push((damage, cost));
        }

        if weapon_stats.is_empty() {
            return None;
        }

        let ((damage, mut cost), _) = best_dpe;

        let optimal_hits = (target_health / damage).floor();
        target_health -= optimal_hits * damage;
        cost *= optimal_hits;

        // Figure out the best weapon to deal the last bit of damage
        cost += weapon_stats
            .into_iter()
            .map(|(damage, cost)| (target_health / damage).ceil() * cost)
            .min_by(f32::total_cmp)?;

        // On arbitrary energy costs and damage amounts this procedure might choose suboptimal weapons to use, but for the defaults it should be exhaustive

        Some(cost)
    }

    /// Returns the damage and cost of the weapon after all modifiers
    fn weapon_stats(&self, weapon: Skill, flying_target: bool) -> (f32, f32) {
        let damage_mod = self.damage_mod(flying_target, matches!(weapon, Skill::Bow));

        let damage = weapon.total_damage(self.settings.difficulty.charge_grenade()) * damage_mod;

        let cost = self.use_cost(weapon);

        (damage, cost)
    }

    pub fn owned_weapons<const TARGET_IS_WALL: bool>(
        &self,
    ) -> impl Iterator<Item = Skill> + use<'_, 'graph, TARGET_IS_WALL> {
        self.owned_weapons_from(self.settings.difficulty.weapons::<TARGET_IS_WALL>())
    }

    pub fn owned_ranged_weapons(&self) -> impl Iterator<Item = Skill> + use<'_, 'graph> {
        self.owned_weapons_from(self.settings.difficulty.ranged_weapons())
    }

    pub fn owned_shield_weapons(&self) -> impl Iterator<Item = Skill> + use<'_, 'graph> {
        self.owned_weapons_from(&SHIELD_WEAPONS)
    }

    fn owned_weapons_from<'a>(
        &'a self,
        weapons: &'a [Skill],
    ) -> impl Iterator<Item = Skill> + use<'a, 'graph> {
        weapons.iter().copied().filter(|weapon| self.skill(*weapon))
    }

    pub fn inventory_display(&self) -> InventoryDisplay<'_, 'graph, 'settings, 'perf, 'log> {
        InventoryDisplay { world: self }
    }
}

impl Simulation for World<'_, '_, '_, '_> {
    fn world_state(&self) -> &WorldState {
        self.state.world_state()
    }

    fn world_state_mut(&mut self) -> &mut WorldState {
        self.state.world_state_mut()
    }

    fn store_impl(&mut self, uber_identifier: UberIdentifier, value: UberStateValue) -> &[usize] {
        self.state.store_impl(uber_identifier, value)
    }

    fn on_change(&mut self, uber_identifier: UberIdentifier, output: &CommandsOutput) {
        self.update_reached(uber_identifier, output);
    }

    fn on_shop_unhidden(&mut self, uber_identifier: UberIdentifier, output: &CommandsOutput) {
        self.update_shop_unhidden(uber_identifier, output);
    }

    fn on_shop_unlocked(&mut self, uber_identifier: UberIdentifier, output: &CommandsOutput) {
        self.update_shop_unlocked(uber_identifier, output);
    }

    // Not sure how we could use the cache-efficient specialized stores without invalidating our reach

    fn spirit_light(&self) -> i32 {
        self.state.spirit_light()
    }

    fn gorlek_ore(&self) -> i32 {
        self.state.gorlek_ore()
    }

    fn keystones(&self) -> i32 {
        self.state.keystones()
    }

    fn shard_slots(&self) -> i32 {
        self.state.shard_slots()
    }

    fn base_max_life(&self) -> f32 {
        self.state.base_max_life()
    }

    fn max_life(&self) -> f32 {
        // TODO does this get optimized into the branchless variant? Maybe just write it branchless...
        // Also I guess this could be cached since settings are immutable?
        // Could store the function pointer for which to invoke...
        if self.settings.difficulty.vitality() {
            self.state.max_life()
        } else {
            self.base_max_life()
        }
    }

    fn base_max_energy(&self) -> f32 {
        self.state.base_max_energy()
    }

    fn max_energy(&self) -> f32 {
        if self.settings.difficulty.energy_shard() {
            self.state.max_energy()
        } else {
            self.base_max_energy()
        }
    }

    fn skill(&self, skill: Skill) -> bool {
        self.state.skill(skill)
    }

    fn shard(&self, shard: Shard) -> bool {
        self.state.shard(shard)
    }

    fn teleporter(&self, teleporter: Teleporter) -> bool {
        self.state.teleporter(teleporter)
    }

    fn clean_water(&self) -> bool {
        self.state.clean_water()
    }

    fn weapon_upgrade(&self, weapon_upgrade: WeaponUpgrade) -> bool {
        self.state.weapon_upgrade(weapon_upgrade)
    }

    fn skills(&self) -> impl Iterator<Item = Skill> + '_ {
        self.state.skills()
    }

    fn shards(&self) -> impl Iterator<Item = Shard> + '_ {
        self.state.shards()
    }

    fn teleporters(&self) -> impl Iterator<Item = Teleporter> + '_ {
        self.state.teleporters()
    }

    fn weapon_upgrades(&self) -> impl Iterator<Item = WeaponUpgrade> + '_ {
        self.state.weapon_upgrades()
    }
}

impl Snapshot for World<'_, '_, '_, '_> {
    fn snapshot(&mut self) {
        self.state.snapshot();
        self.reach.snapshot();
    }

    fn restore_snapshot(&mut self) {
        self.state.restore_snapshot();
        self.reach.restore_snapshot();
    }
}

pub struct InventoryDisplay<'world, 'graph, 'settings, 'perf, 'log> {
    world: &'world World<'graph, 'settings, 'perf, 'log>,
}

impl Display for InventoryDisplay<'_, '_, '_, '_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn comma(f: &mut fmt::Formatter<'_>, first: &mut bool) -> fmt::Result {
            if mem::take(first) {
                Ok(())
            } else {
                write!(f, ", ")
            }
        }

        fn item<T>(f: &mut fmt::Formatter<'_>, first: &mut bool, name: T) -> fmt::Result
        where
            T: Display,
        {
            comma(f, first)?;
            write!(f, "{name}")
        }

        fn amount_item<T>(
            f: &mut fmt::Formatter<'_>,
            first: &mut bool,
            amount: T,
            name: &str,
        ) -> fmt::Result
        where
            T: Display,
        {
            comma(f, first)?;
            write!(f, "{amount} {name}")
        }

        fn resource<const PLURAL_S: bool>(
            f: &mut fmt::Formatter<'_>,
            first: &mut bool,
            amount: i32,
            name: &str,
        ) -> fmt::Result {
            if amount > 0 {
                amount_item(f, first, amount, name)?;

                if PLURAL_S && amount > 1 {
                    write!(f, "s")?;
                }
            }

            Ok(())
        }

        fn iter_item<I, T>(f: &mut fmt::Formatter<'_>, first: &mut bool, mut iter: I) -> fmt::Result
        where
            I: Iterator<Item = T>,
            T: Display,
        {
            iter.try_for_each(|name| item(f, first, name))
        }

        fn bool_item(
            f: &mut fmt::Formatter<'_>,
            first: &mut bool,
            owned: bool,
            name: &str,
        ) -> fmt::Result {
            if owned {
                item(f, first, name)
            } else {
                Ok(())
            }
        }

        let mut first = true;

        amount_item(f, &mut first, self.world.base_max_life(), "Life")?;
        amount_item(f, &mut first, self.world.base_max_energy(), "Energy")?;
        resource::<false>(f, &mut first, self.world.spirit_light(), "Spirit Light")?;
        resource::<false>(f, &mut first, self.world.gorlek_ore(), "Gorlek Ore")?;
        resource::<true>(f, &mut first, self.world.keystones(), "Keystone")?;
        resource::<true>(f, &mut first, self.world.shard_slots(), "Shard Slot")?;
        iter_item(f, &mut first, self.world.skills().map(Skill::display_name))?;
        iter_item(f, &mut first, self.world.shards().map(Shard::display_name))?;
        iter_item(
            f,
            &mut first,
            self.world.teleporters().map(Teleporter::display_name),
        )?;
        bool_item(f, &mut first, self.world.clean_water(), "Clean Water")?;
        iter_item(
            f,
            &mut first,
            self.world
                .weapon_upgrades()
                .map(WeaponUpgrade::display_name),
        )?;

        Ok(())
    }
}
