use super::{item_pool::ItemPool, spirit_light::SpiritLightProvider, Seed, SeedUniverse};
use crate::{
    generator::{
        entrances::generate_entrances,
        format_pickups,
        solutions::{solution_weights, Solution, SOLUTION_MAX_ITEMS},
        spawn::{choose_spawn, SpawnOutput},
    },
    item_pool::ItemPoolBuilder,
    spoiler::{NodeSummary, SeedSpoiler, SpoilerGroup, SpoilerItem, SpoilerPlacement},
    World,
};
use itertools::Itertools;
use log::{log_enabled, trace, warn, Level::Trace};
use rand::{
    distr::{weighted::WeightedIndex, Uniform},
    prelude::Distribution,
    seq::{IndexedRandom, SliceRandom},
    RngExt, SeedableRng,
};
use rand_pcg::Pcg64Mcg;
use rustc_hash::FxHashMap;
use std::{cmp::Ordering, fmt::Display, iter, mem, ops::RangeFrom, sync::LazyLock};
use wotw_seedgen_data::{
    assets::{Pickups, PickupsEntry},
    env_or, env_or_else,
    logic_language::output::Node,
    seed_language::{
        compile::{self, ORIGIN_WORLD_STRING},
        output::{
            postprocess, CommandBoolean, CommandString, CommandVoid, CommandsOutput, Concatenator,
            ContainedWrites, ContainedWritesExt, EventBindings, GameEvent, IntermediateOutput,
            IntoConstant, Operation, UberStateCondition, UberStateEvent, UberStateEventBinding,
        },
        simulate::{Simulate, Simulation},
    },
    Area, UberIdentifier, UniverseSettings,
};
use wotw_seedgen_log_capture::LogCapture;
use wotw_seedgen_seed::SeedgenInfo;

// TODO decide default using statistic
pub(super) static SPAWN_SLOTS: LazyLock<usize> = LazyLock::new(|| env_or("SPAWN_SLOTS", 7));

const UNSHARED_ITEMS: usize = 5; // How many items to place per world that are guaranteed not being sent to another world

static MIN_PLACEHOLDERS: LazyLock<usize> =
    LazyLock::new(|| env_or_else("MIN_PLACEHOLDERS", || 2 + *SOLUTION_MAX_ITEMS));

static MAX_PLACEHOLDERS: LazyLock<usize> = LazyLock::new(|| {
    env_or_else("MAX_PLACEHOLDERS", || {
        10 + SOLUTION_MAX_ITEMS.saturating_mul(2)
    })
});

pub struct Context<'graph, 'settings, 'perf, 'log> {
    rng: Pcg64Mcg,
    worlds: Vec<WorldContext<'graph, 'settings, 'perf, 'log>>,
    settings: &'settings UniverseSettings,
    /// Distribution for random orderings
    ordering_distribution: OrderingDistribution,
    /// next multiworld uberState id to use
    multiworld_state_index: RangeFrom<i32>,
    /// current placement step
    step: usize,
    /// spoiler being populated over the course of generation
    spoiler: SeedSpoiler,
    log_capture: &'log LogCapture,
}

pub struct WorldContext<'graph, 'settings, 'perf, 'log> {
    rng: Pcg64Mcg,
    world: World<'graph, 'settings, 'perf, 'log>,
    output: IntermediateOutput<'log>,
    /// world index of this world
    index: usize,
    /// ready-made string for referencing this world in the log
    log_index: String,
    /// remaining items to place
    item_pool: ItemPool<'log>,
    /// generates appropriate spirit light amounts
    spirit_light_provider: SpiritLightProvider,
    /// all remaining pickups which need to be assigned random placements
    needs_placement: Vec<&'graph PickupsEntry>,
    /// unreachable pickups which should be assigned extra spirit light
    unreachable: Vec<&'graph PickupsEntry>,
    /// initial length of `needs_placement`
    total_pickups: f32,
    /// cost of ks doors already opened on spawn, which will be ignored for forced keystones
    initial_ks_cost: usize,
    /// how many pickups should be assigned spirit light placements
    spirit_light_placements_remaining: usize,
    /// pickups which have been reached but explicitely haven't been assigned a placement yet to leave space for later progressions
    placeholders: Vec<&'graph PickupsEntry>,
    /// indices into `needs_placement` for pickups that are reachable and may be used for placements in this step
    reached_needs_placement: Vec<usize>,
    /// indices into `needs_placement` for pickups that have received a placement and should be removed before the next placement step
    received_placement: Vec<usize>,
    /// number of pickups in `reached` that can give items
    reached_item_locations: usize,
    /// number of remaining allowed placements on spawn
    spawn_slots: usize,
    // TODO is this still needed for multiworld quality?
    /// number of remaining placements that should not be placed outside of the own world
    unshared_items: usize,
}

impl<'graph, 'settings, 'perf, 'log> Context<'graph, 'settings, 'perf, 'log> {
    pub fn new(
        rng: &mut Pcg64Mcg,
        worlds: Vec<(
            World<'graph, 'settings, 'perf, 'log>,
            IntermediateOutput<'log>,
        )>,
        settings: &'settings UniverseSettings,
        log_capture: &'log LogCapture,
    ) -> Result<Self, String> {
        let multiworld = worlds.len() > 1;

        let mut worlds = worlds
            .into_iter()
            .enumerate()
            .map(|(index, (world, output))| {
                WorldContext::new(rng, world, output, index, multiworld)
            })
            .collect::<Result<Vec<_>, _>>()?;

        let mut universe_placements = 0;
        let mut universe_item_count = 0;

        for world in &worlds {
            universe_placements += world.needs_placement.len();
            universe_item_count += world.item_pool.len()
                + world.output.modifiers.area_preplacements.len()
                + world.output.modifiers.world_preplacements.len()
                + 1;
        }

        if universe_item_count >= universe_placements {
            warn!(
                "{universe_item_count} total items but only {universe_placements} total placements"
            );
        }

        let mut universe_spirit_light_placements =
            universe_placements.saturating_sub(universe_item_count) as f32;
        let mut universe_placements = universe_placements as f32;

        trace!(
            logger: log_capture,
            "Universe has {universe_spirit_light_placements}/{universe_placements} spirit light placements"
        );

        for world in &mut worlds {
            let world_placements = world.needs_placement.len() as f32;
            let world_spirit_light_placements = (universe_spirit_light_placements
                * (world_placements / universe_placements))
                .round();

            universe_spirit_light_placements -= world_spirit_light_placements;
            universe_placements -= world_placements;

            debug_assert!(world_spirit_light_placements <= world_placements);

            world.spirit_light_placements_remaining =
                usize::max(world_spirit_light_placements as usize, 1);

            trace!(
                logger: log_capture,
                "{log_index}Assigned {spirit_light_placements}/{placements} placements for spirit light",
                log_index = world.log_index,
                spirit_light_placements = world.spirit_light_placements_remaining,
                placements = world_placements,
            );

            // TODO how should !add_item(spirit_light(100)) behave?
            world.spirit_light_provider.init(
                world.output.modifiers.total_spirit_light(),
                world.spirit_light_placements_remaining,
            );
        }

        let ordering_distribution = OrderingDistribution::new(rng);

        let spawns = worlds
            .iter()
            .map(|world_context| {
                world_context.world.graph.nodes[world_context.world.spawn]
                    .identifier()
                    .to_string()
            })
            .collect();

        // TODO is this possible earlier to avoid the need to filter through nodes?
        // otherwise, it would at least be unnecessary if no world has entrance randomization
        let entrance_identifier_map = worlds[0]
            .world
            .graph
            .nodes
            .iter()
            .filter_map(Node::try_as_anchor_ref)
            .filter_map(|anchor| {
                anchor
                    .entrance
                    .as_ref()
                    .map(|entrance| (entrance.id, &anchor.identifier))
            })
            .collect::<FxHashMap<_, _>>();

        let entrances = worlds
            .iter()
            .map(|world_context| {
                if world_context.world.settings.randomize_entrances.is_some() {
                    let mut entrances = (1..=32)
                        .map(|entrance_id| {
                            let target_entrance_id = world_context
                                .world
                                .fetch_integer(UberIdentifier::entrances(entrance_id));

                            (entrance_id, target_entrance_id)
                        })
                        .collect::<Vec<_>>();

                    entrances.sort_unstable_by_key(|(_, target)| *target);

                    entrances
                        .into_iter()
                        .map(|(from, to)| {
                            (
                                entrance_identifier_map[&from].clone(),
                                entrance_identifier_map[&to].clone(),
                            )
                        })
                        .collect()
                } else {
                    vec![]
                }
            })
            .collect();

        // TODO move some of the above logic into SeedSpoiler::new?
        let spoiler = SeedSpoiler::new(spawns, entrances);

        Ok(Self {
            rng: Pcg64Mcg::from_rng(&mut *rng),
            worlds,
            settings,
            ordering_distribution,
            multiworld_state_index: 0..,
            step: 0,
            spoiler,
            log_capture,
        })
    }

    pub fn attempt_placements(
        mut self,
        pickups: &Pickups,
        debug: bool,
    ) -> Result<SeedUniverse, String> {
        self.preplacements()?;

        loop {
            self.next_step();

            if self.force_keystones() {
                continue;
            }

            self.update_reached();

            if self.is_everything_reached() {
                self.place_remaining();
                self.sort_spoiler_placements();

                break;
            }

            if !self.place_random() {
                if let Some((target_world_index, progression)) = self.choose_progression()? {
                    self.place_forced(target_world_index, progression);
                }
            }
        }

        Ok(self.finish(pickups, debug))
    }

    fn preplacements(&mut self) -> Result<(), String> {
        for world_context in &mut self.worlds {
            world_context.preplacements(&mut self.spoiler.preplacements)?;
        }

        Ok(())
    }

    fn next_step(&mut self) {
        self.sort_spoiler_placements();

        self.step += 1;
        trace!(logger: self.log_capture, "--- Placement step #{}", self.step);

        self.spoiler.groups.push(SpoilerGroup::default());

        if cfg!(debug_assertions) {
            self.verify_remaining_counts();
        }
    }

    fn sort_spoiler_placements(&mut self) {
        if self.step > 0 {
            self.spoiler.groups[self.step - 1]
                .placements
                .sort_unstable_by(|a, b| {
                    let a_commands = &self.worlds[a.target_world_index].output.commands;
                    let mut a_common_items = a
                        .item
                        .command
                        .contained_uber_state_writes(a_commands)
                        .common_items();
                    let b_commands = &self.worlds[b.target_world_index].output.commands;
                    let mut b_common_items = b
                        .item
                        .command
                        .contained_uber_state_writes(b_commands)
                        .common_items();

                    match (a_common_items.next(), b_common_items.next()) {
                        (None, None) => b.item.name.cmp(&a.item.name),
                        (Some(_), None) => Ordering::Greater,
                        (None, Some(_)) => Ordering::Less,
                        (Some(a), Some(b)) => b.cmp(&a),
                    }
                });
        }
    }

    fn update_reached(&mut self) {
        for world_context in &mut self.worlds {
            world_context.update_reached();
        }

        self.write_reachable_spoiler();
    }

    fn write_reachable_spoiler(&mut self) {
        self.spoiler.groups[self.step - 1].reachable = self
            .worlds
            .iter()
            .map(|world_context| {
                world_context
                    .reached_needs_placement
                    .iter()
                    .map(|index| NodeSummary::new(world_context.needs_placement[*index]))
                    .collect()
            })
            .collect();
    }

    fn is_everything_reached(&self) -> bool {
        self.worlds
            .iter()
            .all(|world| world.reached_needs_placement.len() == world.needs_placement.len())
    }

    fn force_keystones(&mut self) -> bool {
        let mut new_progressions = false;

        for world_index in 0..self.worlds.len() {
            let world_context = &mut self.worlds[world_index];

            let owned_keystones = world_context.world.keystones();
            if owned_keystones < 2 {
                continue;
            }

            let required_keystones =
                world_context.world.reached_ks_cost() - world_context.initial_ks_cost;
            let missing_keystones = required_keystones.saturating_sub(owned_keystones as usize);
            if missing_keystones == 0 {
                continue;
            }

            // If we had fewer than 4 keystones total so far, the forced keystones might open new progressions.
            // Keystones never get removed from the inventory, so once 4 have been placed doors are always solved.
            new_progressions = owned_keystones < 4;

            trace!(
                logger: self.log_capture,
                "{}Placing {missing_keystones} keystones to avoid keylocks",
                world_context.log_index
            );

            let world_context = &mut self.worlds[world_index];
            let keystone = compile::keystone();

            if !world_context.item_pool.find_remove_amount(
                &keystone,
                missing_keystones,
                &world_context.output,
            ) {
                // TODO but this breaks the expected spirit light placements...
                warn!(logger: self.log_capture, "Not enough keystones in the item pool for forced keystone progression, placing anyway");
            }

            for _ in 0..missing_keystones {
                self.force_place_command(keystone.clone(), world_index);
            }
        }

        new_progressions
    }

    fn place_remaining(&mut self) {
        trace!(logger: self.log_capture, "All locations reached. Placing remaining items");

        for origin_world_index in 0..self.worlds.len() {
            let world_context = &mut self.worlds[origin_world_index];

            world_context.prepare_remaining_placements();

            let remaining_shops = world_context
                .needs_placement
                .extract_if(.., |pickup| pickup.uber_identifier.is_shop())
                .collect::<Vec<_>>();

            for shop_pickup in remaining_shops {
                self.place_random_from_item_pool_at(shop_pickup, origin_world_index);
            }
        }

        for target_world_index in 0..self.worlds.len() {
            for command in self.worlds[target_world_index].item_pool.take() {
                self.place_remaining_command(command, target_world_index);
            }
        }

        for world_context in &mut self.worlds {
            world_context.fill_remaining(&mut self.spoiler.groups[self.step - 1].placements);
        }
    }

    fn verify_remaining_counts(&self) {
        trace!(logger: self.log_capture, "Verifying remaining placement counts");

        let mut placements_remaining = 0;
        let mut spirit_light_placements_remaining = 0;
        let mut shop_placements_remaining = 0;

        for world in &self.worlds {
            let world_placements_remaining = world.placements_remaining();
            let world_shop_placements_remaining = world.shop_placements_remaining();

            self.verify_remaining_counts_for(
                &world.log_index,
                world_placements_remaining,
                world_shop_placements_remaining,
                world.spirit_light_placements_remaining,
            );

            placements_remaining += world_placements_remaining;
            spirit_light_placements_remaining += world.spirit_light_placements_remaining;
            shop_placements_remaining += world_shop_placements_remaining;
        }

        self.verify_remaining_counts_for(
            "",
            placements_remaining,
            shop_placements_remaining,
            spirit_light_placements_remaining,
        );
    }

    fn verify_remaining_counts_for(
        &self,
        log_index: &str,
        placements: usize,
        shop_placements: usize,
        spirit_light_placements: usize,
    ) {
        trace!(
            logger: self.log_capture,
            "{log_index}Remaining: {placements} placements, {shop_placements} shop placements, {spirit_light_placements} spirit light placements",
        );

        assert!(placements - shop_placements >= spirit_light_placements);
    }

    fn place_remaining_command(&mut self, command: CommandVoid, target_world_index: usize) {
        match self.choose_origin_world_for_remaining() {
            None => warn!(
                logger: self.log_capture,
                "Not enough space to place {target_index}{name}, skipping since everything has been reached",
                name = self.worlds[target_world_index].log_name(&command),
                target_index = self.worlds[target_world_index].log_index,
            ),
            Some(origin_world_index) => {
                let pickup = self.worlds[origin_world_index]
                    .needs_placement
                    .pop()
                    .unwrap();

                self.place_command_at(
                    command,
                    pickup,
                    origin_world_index,
                    target_world_index,
                    false,
                );
            }
        }
    }

    fn choose_origin_world_for_remaining(&mut self) -> Option<usize> {
        let mut world_indices = (0..self.worlds.len()).collect::<Vec<_>>();
        world_indices.shuffle(&mut self.rng);

        world_indices
            .into_iter()
            .find(|index| self.worlds[*index].non_spirit_light_placements_remaining() > 0)
    }

    fn place_random(&mut self) -> bool {
        let mut any_placed = false;

        for origin_world_index in 0..self.worlds.len() {
            let origin_world = &mut self.worlds[origin_world_index];

            let mut non_shop_placements_remaining = origin_world.non_shop_placements_remaining();

            let needs_random_placement = origin_world.reserve_placeholders();
            any_placed |= !needs_random_placement.is_empty();

            for pickup in needs_random_placement {
                if pickup.uber_identifier.is_shop() {
                    self.place_random_from_item_pool_at(pickup, origin_world_index);
                    continue;
                }

                let origin_world = &mut self.worlds[origin_world_index];

                let should_place_spirit_light = self.rng.random_bool(
                    origin_world.spirit_light_placements_remaining as f64
                        / non_shop_placements_remaining as f64,
                );

                if should_place_spirit_light {
                    let batch = origin_world.spirit_light_provider.take();
                    origin_world.spirit_light_placements_remaining -= 1;

                    let command = compile::spirit_light(batch.into(), &mut self.rng);

                    self.place_command_at(
                        command,
                        pickup,
                        origin_world_index,
                        origin_world_index,
                        false,
                    );
                } else {
                    self.place_random_from_item_pool_at(pickup, origin_world_index);
                }

                non_shop_placements_remaining -= 1;
            }
        }

        any_placed
    }

    fn place_random_from_item_pool_at(&mut self, pickup: &PickupsEntry, origin_world_index: usize) {
        let target_world_index = self.choose_target_world_for_random_placement();
        let target_world = &mut self.worlds[target_world_index];

        let item = target_world
            .item_pool
            .choose_random(
                &target_world.output.modifiers.item_metadata,
                &target_world.output.commands,
            )
            .unwrap_or_else(|| {
                // TODO ensure this case is impossible and remove it?
                target_world.backup_gorlek_ore("since the item pool unexpectedly returned nothing")
            });

        self.place_command_at(item, pickup, origin_world_index, target_world_index, false);
    }

    fn choose_progression(&mut self) -> Result<Option<(usize, Solution<'graph>)>, String> {
        let slots = self.progression_slots();

        let mut world_indices = (0..self.worlds.len())
            .map(|index| {
                let world = &self.worlds[index];
                let placements_remaining =
                    world.placements_remaining() as f32 / world.total_pickups;

                trace!(
                    logger: self.log_capture,
                    "{log_index}{placements_remaining:.2}% placements remaining",
                    log_index = world.log_index,
                    placements_remaining = placements_remaining * 100.,
                );

                // Needs to be rolled in advance, otherwise we'd violate the total ordering that the sort expects
                let random_ordering = self.ordering_distribution.sample();

                (index, (placements_remaining, random_ordering))
            })
            .collect::<Vec<_>>();

        world_indices.sort_unstable_by(
            |(_, (a_placements_remaining, a_random_ordering)),
             (_, (b_placements_remaining, b_random_ordering))| {
                b_placements_remaining
                    .total_cmp(a_placements_remaining)
                    .then_with(|| a_random_ordering.cmp(b_random_ordering))
            },
        );

        for (target_world_index, _) in world_indices {
            if let Some(progression) = self.worlds[target_world_index].choose_progression(slots) {
                return Ok(Some((target_world_index, progression)));
            }
        }

        trace!(
            logger: self.log_capture,
            "Unable to find any possible forced progression\n{}",
            self.worlds.iter().format_with("\n", |world_context, f| {
                f(&format_args!(
                    "{index}{len} unreached locations: {identifiers}\nwith these items: {inventory}\nand this item pool: {item_pool}",
                    index = world_context.log_index,
                    len = world_context.needs_placement.len(),
                    identifiers = format_pickups(&world_context.needs_placement),
                    inventory = world_context.world.inventory_display(),
                    item_pool = world_context.item_pool,
                ))
            })
        );

        self.flush_item_pool()?;
        Ok(None)
    }

    fn progression_slots(&self) -> usize {
        self.worlds
            .iter()
            .map(WorldContext::progression_slots)
            .sum()
    }

    fn flush_item_pool(&mut self) -> Result<(), String> {
        // TODO implement new recovery mechanism
        // trace!(logger: self.log_capture, "Placing items which modify uberStates to attempt recovery");

        Err("Failed to reach all locations".to_string())
    }

    fn place_forced(&mut self, target_world_index: usize, progression: Solution<'graph>) {
        let (mut items, spirit_light) = progression.into_inner();

        // Spirit Light has to be placed first since it's more restrictive
        if spirit_light > 0 {
            self.worlds[target_world_index].force_place_spirit_light(
                spirit_light,
                &mut self.spoiler.groups[self.step - 1].placements,
            );
        }

        items.sort_unstable();
        for item in items.into_iter().rev() {
            let command = self.worlds[target_world_index].item_pool.remove(item);
            self.force_place_command(command, target_world_index);
        }
    }

    fn force_place_command(&mut self, command: CommandVoid, target_world_index: usize) {
        let origin_world_index = self.choose_origin_world_for_forced_placement(target_world_index);
        let origin_world = &mut self.worlds[origin_world_index];

        match origin_world.choose_non_spirit_light_location() {
            None => {
                // TODO the spirit light amount generator will not account for this!
                // Using a spawn slot increases the total number of placement locations used.
                // Since nothing changed about what will be placed, this will be a spirit light placement.
                origin_world.spirit_light_placements_remaining += 1;

                if origin_world.spawn_slots > 0 {
                    origin_world.spawn_slots -= 1;

                    trace!(
                        logger: self.log_capture,
                        "Placing forced {target_index}{name} at {origin_index}Spawn",
                        name = self.worlds[target_world_index].log_name(&command),
                        target_index = self.worlds[target_world_index].log_index,
                        origin_index = self.worlds[origin_world_index].log_index
                    );
                } else {
                    warn!(
                        logger: self.log_capture,
                        "Not enough space to place {target_index}{name}, placing at Spawn despite already having too many spawn items",
                        name = self.worlds[target_world_index].log_name(&command),
                        target_index = self.worlds[target_world_index].log_index,
                    );
                }

                self.write_placement_spoiler(
                    origin_world_index,
                    target_world_index,
                    NodeSummary::spawn(),
                    &command,
                    true,
                );

                self.push_command(
                    |event_bindings, command| event_bindings.client[GameEvent::Spawn].push(command),
                    command,
                    origin_world_index,
                    target_world_index,
                );
            }
            Some(pickup) => {
                self.place_command_at(
                    command,
                    pickup,
                    origin_world_index,
                    target_world_index,
                    true,
                );
            }
        }
    }

    // TODO might be worth to do some more single-world happy paths?
    fn choose_origin_world_for_forced_placement(&mut self, target_world_index: usize) -> usize {
        if self.worlds.len() == 1 {
            return target_world_index;
        }

        let target_world = &mut self.worlds[target_world_index];

        if target_world.unshared_items > 0 {
            trace!(
                logger: self.log_capture,
                "{}is not allowed to share items yet, forcing item placement in own world",
                target_world.log_index
            );

            target_world.unshared_items -= 1;
            target_world_index
        } else {
            let mut world_indices = (0..self.worlds.len()).collect::<Vec<_>>();
            world_indices.shuffle(&mut self.rng);

            // TODO we're doing some redundant work here
            // we already figure out whether we have to use the spawn slots here but later we don't use that information
            // and have to recalculate it
            world_indices
                .iter()
                .find(|index| self.worlds[**index].non_spawn_progression_slots() > 0)
                .copied()
                .or_else(|| {
                    world_indices
                        .into_iter()
                        .find(|index| self.worlds[*index].spawn_slots > 0)
                })
                .unwrap_or(target_world_index) // Overplace spawn slots if there's no other way
        }
    }

    fn choose_target_world_for_random_placement(&mut self) -> usize {
        let mut world_indices = (0..self.worlds.len()).collect::<Vec<_>>();
        world_indices.shuffle(&mut self.rng);
        world_indices
            .into_iter()
            .find_or_last(|index| !self.worlds[*index].item_pool.is_empty())
            .unwrap()
    }

    fn origin_name(&self, command: &CommandVoid, target_world_index: usize) -> CommandString {
        let name = self.worlds[target_world_index].name(command);

        match name.into_constant() {
            Ok(value) => format!("<world>{target_world_index}</>'s {value}").into(),
            Err(name) => CommandString::Concatenate {
                operation: Box::new(Operation {
                    left: format!("<world>{target_world_index}</>'s ").into(),
                    operator: Concatenator::Concat,
                    right: name,
                }),
            },
        }
    }

    fn place_command_at(
        &mut self,
        command: CommandVoid,
        pickup: &PickupsEntry,
        origin_world_index: usize,
        target_world_index: usize,
        mark_forced: bool,
    ) {
        trace!(
            logger: self.log_capture,
            "Placing {forced}{target_index}{name} at {origin_index}{pickup}",
            forced = if mark_forced { "forced " } else { "" },
            name = self.worlds[target_world_index].log_name(&command),
            target_index = self.worlds[target_world_index].log_index,
            origin_index = self.worlds[origin_world_index].log_index,
            pickup = pickup.identifier,
        );

        self.write_placement_spoiler(
            origin_world_index,
            target_world_index,
            NodeSummary::new(pickup),
            &command,
            mark_forced,
        );

        self.push_uber_state_event(
            UberStateEvent::pickup(pickup.uber_identifier, pickup.value),
            command,
            origin_world_index,
            target_world_index,
        );
    }

    fn push_uber_state_event(
        &mut self,
        event: UberStateEvent,
        command: CommandVoid,
        origin_world_index: usize,
        target_world_index: usize,
    ) {
        self.push_command(
            push_uber_state_event_binding(event),
            command,
            origin_world_index,
            target_world_index,
        );
    }

    fn push_command<F>(
        &mut self,
        push_event_binding: F,
        command: CommandVoid,
        origin_world_index: usize,
        target_world_index: usize,
    ) where
        F: FnOnce(&mut EventBindings, CommandVoid),
    {
        if origin_world_index == target_world_index {
            self.worlds[origin_world_index].push_event_binding(push_event_binding, command);
        } else {
            let uber_identifier = self.multiworld_state();
            let message = self.origin_name(&command, target_world_index);
            let message_command = CommandVoid::QueuedMessage {
                id: None,
                priority: false,
                message,
                timeout: None,
            };
            let store_command = compile::store_boolean(uber_identifier, true);

            self.worlds[origin_world_index].push_event_binding(
                push_event_binding,
                CommandVoid::Multi {
                    commands: vec![message_command, store_command],
                },
            );

            let set_command = CommandVoid::SetString {
                id: ORIGIN_WORLD_STRING,
                value: format!("from <world>{origin_world_index}</>").into(),
            };
            let unset_command = CommandVoid::SetString {
                id: ORIGIN_WORLD_STRING,
                value: "".into(),
            };

            self.worlds[target_world_index].push_uber_state_event_binding(
                UberStateEvent::Change(uber_identifier), // this is server synced and can't change to false,
                CommandVoid::Multi {
                    commands: vec![set_command, command, unset_command],
                },
            );
        }
    }

    fn multiworld_state(&mut self) -> UberIdentifier {
        UberIdentifier::multiworld(self.multiworld_state_index.next().unwrap())
    }

    fn write_placement_spoiler(
        &mut self,
        origin_world_index: usize,
        target_world_index: usize,
        location: NodeSummary,
        command: &CommandVoid,
        mark_forced: bool,
    ) {
        let item = self.spoiler_item(target_world_index, command);

        let group = &mut self.spoiler.groups[self.step - 1];

        if mark_forced {
            group.forced_items.push(item.clone());
        }

        let placement = SpoilerPlacement {
            origin_world_index,
            target_world_index,
            location,
            item,
        };

        group.placements.push(placement);
    }

    fn spoiler_item(&mut self, target_world_index: usize, command: &CommandVoid) -> SpoilerItem {
        SpoilerItem {
            command: Some(command.clone()),
            name: self.worlds[target_world_index].log_name(command),
        }
    }

    fn finish(mut self, pickups: &Pickups, debug: bool) -> SeedUniverse {
        let mut output = self
            .worlds
            .iter_mut()
            .map(|world| &mut world.output)
            .collect::<Vec<_>>();

        let placeholder_maps = postprocess(&mut output, pickups, &mut self.rng);

        SeedUniverse {
            worlds: self
                .worlds
                .into_iter()
                .zip(placeholder_maps)
                .map(|(world_context, placeholder_map)| {
                    let (seedgen_info, output) = world_context.finish(self.settings);
                    Seed::new(output, placeholder_map, debug).with_seedgen_info(seedgen_info)
                })
                .collect(),
            spoiler: self.spoiler,
        }
    }
}

impl<'graph, 'settings, 'perf, 'log> WorldContext<'graph, 'settings, 'perf, 'log> {
    fn new(
        rng: &mut Pcg64Mcg,
        mut world: World<'graph, 'settings, 'perf, 'log>,
        mut output: IntermediateOutput<'log>,
        index: usize,
        multiworld: bool,
    ) -> Result<Self, String> {
        let mut rng = Pcg64Mcg::from_rng(&mut *rng);

        let log_index = if multiworld {
            format!("[{index}] ")
        } else {
            String::new()
        };

        let log_capture = world.log_capture;

        let mut item_pool = ItemPoolBuilder::new(&mut rng, &output.commands)
            .with_log_capture(log_capture)
            .with_log_index(log_index.clone());

        for (command, amount) in mem::take(&mut output.modifiers.item_pool_changes) {
            if amount >= 0 {
                item_pool.add_amount(command.clone(), amount as usize, &output.commands);
            } else {
                item_pool.remove_amount(&command, (-amount) as usize, &output);
            }
        }

        let item_pool = item_pool.finish();

        world.simulate(&GameEvent::Initialize, &output.commands);
        world.simulate(&GameEvent::Spawn, &output.commands);
        world.simulate(&GameEvent::SaveLoaded, &output.commands);

        let initial_ks_cost = world.reached_ks_cost();

        // TODO instead of timing this after the spawn simulation to avoid unsettings the known entrance connections,
        // maybe this could be resolved with whatever mechanism will implement launch fragments behaving differently
        // between client and simulation?
        generate_entrances(&mut world, &mut output.commands, &mut rng, log_capture)?;

        // TODO technically I think this should be after preplacements somehow?
        // Because this will make wrong assumptions about the total reach if important items are in preplacements.
        let SpawnOutput {
            total_reach: needs_placement,
            unreachable,
        } = choose_spawn(&mut rng, &mut world, &log_index, &item_pool, &mut output)?;

        let total_pickups = needs_placement.len() as f32;

        for identifier in &output.modifiers.logical_state_sets {
            world.set_logical_state(identifier);
        }

        world.traverse_spawn(&output.commands);

        let spirit_light_provider = SpiritLightProvider::new(&mut rng);

        Ok(Self {
            rng,
            world,
            output,
            index,
            log_index,
            item_pool,
            spirit_light_provider,
            needs_placement,
            unreachable,
            total_pickups,
            initial_ks_cost,
            spirit_light_placements_remaining: 0,
            placeholders: Vec::new(),
            reached_needs_placement: Vec::new(),
            received_placement: Vec::new(),
            reached_item_locations: 0,
            spawn_slots: *SPAWN_SLOTS,
            unshared_items: UNSHARED_ITEMS,
        })
    }

    fn preplacements(
        &mut self,
        preplacement_spoiler: &mut Vec<SpoilerPlacement>,
    ) -> Result<(), String> {
        trace!(logger: self.item_pool.log_capture, "{}Generating preplacements", self.log_index);

        self.hi_torin(preplacement_spoiler);

        let mut area_reachable = FxHashMap::default();
        let mut area_unreachable = FxHashMap::default();

        for (command, area) in mem::take(&mut self.output.modifiers.area_preplacements) {
            let pickup = self.choose_area_preplacement_location(
                &command,
                &mut area_reachable,
                &mut area_unreachable,
                area,
            )?;

            self.preplace(pickup, command, preplacement_spoiler);
        }

        for command in mem::take(&mut self.output.modifiers.world_preplacements) {
            let pickup = self.choose_world_preplacement_location(&command)?;

            self.preplace(pickup, command, preplacement_spoiler);
        }

        Ok(())
    }

    fn choose_area_preplacement_location(
        &mut self,
        command: &CommandVoid,
        area_reachable: &mut FxHashMap<Area, Vec<usize>>,
        area_unreachable: &mut FxHashMap<Area, Vec<usize>>,
        area: Area,
    ) -> Result<&'graph PickupsEntry, String> {
        fn area_pickups<'a>(
            area_pickups: &'a mut FxHashMap<Area, Vec<usize>>,
            area: Area,
            pickups: &[&PickupsEntry],
        ) -> &'a mut Vec<usize> {
            area_pickups.entry(area).or_insert_with(|| {
                pickups
                    .iter()
                    .enumerate()
                    .filter(|(_, pickup)| pickup.area == area)
                    .map(|(index, _)| index)
                    .collect()
            })
        }

        self.choose_preplacement_location(
            command,
            format_args!("in {area}"),
            |reachable| {
                area_pickups(area_reachable, area, reachable)
                    .pop()
                    .map(|index| reachable.swap_remove(index))
            },
            |unreachable| {
                area_pickups(area_unreachable, area, unreachable)
                    .pop()
                    .map(|index| unreachable.swap_remove(index))
            },
            |pickup| pickup.area == area,
        )
    }

    fn choose_world_preplacement_location(
        &mut self,
        command: &CommandVoid,
    ) -> Result<&'graph PickupsEntry, String> {
        self.choose_preplacement_location(
            command,
            "",
            |reachable| reachable.pop(),
            |unreachable| unreachable.pop(),
            |_| true,
        )
    }

    fn choose_preplacement_location(
        &mut self,
        command: &CommandVoid,
        restriction_display: impl Display,
        find_reachable: impl FnOnce(&mut Vec<&'graph PickupsEntry>) -> Option<&'graph PickupsEntry>,
        find_unreachable: impl FnOnce(&mut Vec<&'graph PickupsEntry>) -> Option<&'graph PickupsEntry>,
        disabled_filter: impl Fn(&PickupsEntry) -> bool,
    ) -> Result<&'graph PickupsEntry, String> {
        if let Some(pickup) = find_reachable(&mut self.needs_placement) {
            return Ok(pickup);
        }

        if let Some(pickup) = find_unreachable(&mut self.unreachable) {
            warn!(
                logger: self.item_pool.log_capture,
                "{log_index}No reachable locations to preplace {command}{restriction_display}. Forcing into unreachable location {pickup}",
                log_index = self.log_index,
                command = self.log_name(command),
                pickup = pickup.identifier,
            );

            return Ok(pickup);
        }

        let area_disabled =
            self.world
                .graph
                .nodes
                .choose_weighted(&mut self.rng, |node| match node {
                    Node::Pickup(pickup) => disabled_filter(pickup) as u8,
                    _ => 0,
                });

        match area_disabled {
            Ok(node) => {
                let pickup = node.expect_pickup();

                warn!(
                    logger: self.item_pool.log_capture,
                    "{log_index}No locations to preplace {command}{restriction_display}. Forcing into disabled location {pickup}",
                    log_index = self.log_index,
                    command = self.log_name(command),
                    pickup = pickup.identifier,
                );

                Ok(pickup)
            }
            Err(_) => Err(format!(
                "{log_index}No locations exist to preplace {command}{restriction_display}",
                log_index = self.log_index,
                command = self.log_name(command),
            )),
        }
    }

    fn hi_torin(&mut self, preplacement_spoiler: &mut Vec<SpoilerPlacement>) {
        let command = compile::spirit_light(1.into(), &mut self.rng);

        match self.needs_placement.pop() {
            None => warn!(
                logger: self.item_pool.log_capture,
                "{index}Failed to preplace {name} since no free placement location was available",
                index = self.log_index,
                name = self.log_name(&command),
            ),
            Some(pickup) => self.preplace(pickup, command, preplacement_spoiler),
        }
    }

    fn preplace(
        &mut self,
        pickup: &PickupsEntry,
        command: CommandVoid,
        placement_spoiler: &mut Vec<SpoilerPlacement>,
    ) {
        trace!(
            logger: self.item_pool.log_capture,
            "{index}Preplacing {name} at {pickup}",
            index = self.log_index,
            name = self.log_name(&command),
            pickup = pickup.identifier,
        );

        self.write_placement_spoiler(pickup, &command, placement_spoiler);

        let condition = CommandBoolean::pickup_condition(pickup.uber_identifier, pickup.value);
        let already_reached = self.world.simulate(&condition, &self.output.commands);
        if already_reached {
            command.simulate(&mut self.world, &self.output.commands);
        }

        let event_bindings = &mut self.output.commands.event_bindings.uber_state;
        let event = UberStateEvent::Condition(UberStateCondition::new(condition));
        let event_index = event_bindings.insert(UberStateEventBinding {
            event,
            action: command,
        });
        if !already_reached {
            let event = &mut event_bindings.get_mut_without_registering()[event_index].event;
            self.world.register_event(event, event_index);
        }
    }

    fn update_reached(&mut self) {
        self.update_needs_placement();

        self.reached_needs_placement = self
            .needs_placement
            .iter()
            .enumerate()
            .filter(|(_, pickup)| self.world.reached_pickups().contains(**pickup))
            .map(|(index, _)| index)
            .collect();

        self.reached_item_locations = self.world.reached_pickup_count();

        trace!(
            logger: self.item_pool.log_capture,
            "{log_index}{amount} reached location{location_s} that need{need_s} placements: {reached_needs_placement}",
            log_index = self.log_index,
            amount = self.reached_needs_placement.len(),
            location_s = if self.reached_needs_placement.len() == 1 { "" } else { "s" },
            need_s = if self.reached_needs_placement.len() == 1 { "s" } else { "" },
            reached_needs_placement = self
                .reached_needs_placement
                .iter()
                .map(|index| &self.needs_placement[*index].identifier)
                .format(", ")
        );
    }

    fn update_needs_placement(&mut self) {
        let mut received_placement = mem::take(&mut self.received_placement);
        received_placement.sort_unstable();

        for pickup_index in received_placement.into_iter().rev() {
            self.needs_placement.swap_remove(pickup_index);
        }
    }

    fn placements_remaining(&self) -> usize {
        self.needs_placement.len() - self.received_placement.len() + self.placeholders.len()
    }

    fn non_spirit_light_placements_remaining(&self) -> usize {
        self.placements_remaining() - self.spirit_light_placements_remaining
    }

    fn shop_placements_remaining(&self) -> usize {
        fn count_in<'i, I: Iterator<Item = &'i PickupsEntry>>(iter: I) -> usize {
            iter.filter(|placement| placement.uber_identifier.is_shop())
                .count()
        }

        count_in(iter::chain(&self.needs_placement, &self.placeholders).copied())
            - count_in(
                self.received_placement
                    .iter()
                    .map(|index| self.needs_placement[*index]),
            )
    }

    fn non_shop_placements_remaining(&self) -> usize {
        self.placements_remaining() - self.shop_placements_remaining()
    }

    fn reserve_placeholders(&mut self) -> Vec<&'graph PickupsEntry> {
        self.received_placement
            .extend(self.reached_needs_placement.iter().copied());

        let desired_placeholders = usize::max(
            *MIN_PLACEHOLDERS,
            usize::min(
                *MAX_PLACEHOLDERS,
                usize::max(
                    self.placeholders.len(),
                    (self.reached_needs_placement.len() + self.placeholders.len()) * 2 / 3,
                ),
            ),
        );
        let new_placeholders = usize::min(desired_placeholders, self.reached_needs_placement.len());
        let kept_placeholders = usize::min(
            desired_placeholders - new_placeholders,
            self.placeholders.len(),
        );

        let released_placeholders = self.placeholders.split_off(kept_placeholders);
        let placeholders = self
            .reached_needs_placement
            .split_off(self.reached_needs_placement.len() - new_placeholders)
            .into_iter()
            .map(|index| self.needs_placement[index]);

        self.placeholders.extend(placeholders);
        self.placeholders.shuffle(&mut self.rng);

        let needs_placement = mem::take(&mut self.reached_needs_placement)
            .into_iter()
            .map(|index| self.needs_placement[index])
            .chain(released_placeholders)
            .collect::<Vec<_>>();

        trace!(
            logger: self.item_pool.log_capture,
            "{log_index}Keeping {amount}/{total} placeholders: {placeholders}",
            log_index = self.log_index,
            amount = self.placeholders.len(),
            total = self.placeholders.len() + needs_placement.len(),
            placeholders = format_pickups(&self.placeholders),
        );

        needs_placement
    }

    fn progression_slots(&self) -> usize {
        self.non_spawn_progression_slots() + self.spawn_slots
    }

    fn non_spawn_progression_slots(&self) -> usize {
        usize::min(
            self.reached_needs_placement.len() + self.placeholders.len(),
            self.non_spirit_light_placements_remaining(),
        )
    }

    fn spirit_light_progression_slots(&self) -> usize {
        usize::min(
            self.reached_needs_placement
                .iter()
                .map(|pickup_index| &self.needs_placement[*pickup_index])
                .chain(&self.placeholders)
                .filter(|pickup| !pickup.uber_identifier.is_shop())
                .count(),
            self.spirit_light_placements_remaining,
        )
    }

    fn choose_progression(&mut self, slots: usize) -> Option<Solution<'graph>> {
        trace!(logger: self.item_pool.log_capture, "{}Attempting forced progression", self.log_index);

        let spirit_light_slots = self.spirit_light_progression_slots();

        let progressions = self.world.find_solutions(
            &self.item_pool,
            self.spirit_light_provider.remaining(),
            &self.output,
            slots,
            spirit_light_slots,
            None,
        );

        if progressions.is_empty() {
            trace!(logger: self.item_pool.log_capture, "{}No forced progression found", self.log_index);

            return None;
        }

        self.choose_from_progressions(progressions, slots, spirit_light_slots)
    }

    fn choose_from_progressions(
        &mut self,
        progressions: Vec<Solution<'graph>>,
        slots: usize,
        spirit_light_slots: usize,
    ) -> Option<Solution<'graph>> {
        let mut with_weights = self.calculate_weights(progressions, slots);

        while !with_weights.is_empty() {
            let weights =
                WeightedIndex::new(with_weights.iter().map(|(_, weight)| *weight)).unwrap();
            let (progression, _) = with_weights.swap_remove(weights.sample(&mut self.rng));

            if progression.new_reached > 0 {
                return Some(progression);
            }

            let progressions = self.world.continue_solution(
                progression.clone(),
                &self.item_pool,
                self.spirit_light_provider.remaining(),
                &self.output,
                slots,
                spirit_light_slots,
            );

            if !progressions.is_empty() {
                let choice = self.choose_from_progressions(progressions, slots, spirit_light_slots);

                if choice.is_some() {
                    return choice;
                }
            }
        }

        None
    }

    fn calculate_weights(
        &mut self,
        progressions: Vec<Solution<'graph>>,
        slots: usize,
    ) -> Vec<(Solution<'graph>, f32)> {
        let mut with_weights = solution_weights(
            progressions,
            &self.item_pool,
            &self.output,
            slots,
            self.spawn_slots,
        );

        // The order returned by find_solutions is not portable, so we have to sort before our weighted choice.
        // The weights are a good pick for primary key because they are fast to compare and quite unique;
        // the backup solution comparison has some minor optimizations as well.
        // As a bonus, we already have sorted weights for the trace log, which is why we order bigger first.
        with_weights.sort_unstable_by(|(a, a_weight), (b, b_weight)| {
            b_weight.total_cmp(a_weight).then_with(|| a.cmp(b))
        });

        if log_enabled!(logger: self.item_pool.log_capture, Trace) {
            self.log_weights(&with_weights);
        }

        with_weights
    }

    // seedgen output should remain the same whether logging is enabled or not, so we have to sort an owned clone
    fn log_weights(&mut self, progressions: &[(Solution<'graph>, f32)]) {
        let total_weight = progressions.iter().map(|(_, weight)| weight).sum::<f32>();

        trace!(
            logger: self.item_pool.log_capture,
            "{log_index}{amount} option{s} for forced progression:\n{progressions}",
            log_index = self.log_index.clone(),
            amount = progressions.len(),
            s = if progressions.len() == 1 { "" } else { "s" },
            progressions = progressions
                .iter()
                .format_with("\n", |(solution, weight), f| {
                    f(&format_args!(
                        "- {chance:.2}% (reaches {new_reached}): {items}",
                        chance = (weight / total_weight) * 100.,
                        new_reached = solution.new_reached,
                        items = solution.display(&self.item_pool, &self.output),
                    ))
                })
        );
    }

    fn force_place_spirit_light(
        &mut self,
        mut amount: i32,
        placement_spoiler: &mut Vec<SpoilerPlacement>,
    ) {
        let mut next_spirit_light_location = self.choose_spirit_light_location().unwrap();
        let mut next_batch = self.spirit_light_provider.take();

        loop {
            amount -= next_batch;

            if amount <= 0 {
                break;
            }

            match self.choose_spirit_light_location() {
                None => {
                    trace!(logger: self.item_pool.log_capture, "Not enough space to place spirit light, forcing remaining amount");

                    next_batch += amount;
                    break;
                }
                Some(pickup) => {
                    self.place_spirit_light(
                        next_spirit_light_location,
                        next_batch,
                        placement_spoiler,
                    );

                    next_spirit_light_location = pickup;
                    next_batch = self.spirit_light_provider.take();
                }
            }
        }

        self.place_spirit_light(next_spirit_light_location, next_batch, placement_spoiler);
    }

    fn choose_non_spirit_light_location(&mut self) -> Option<&'graph PickupsEntry> {
        if self.non_spirit_light_placements_remaining() == 0 {
            return None;
        }

        if self.non_shop_placements_remaining() == self.spirit_light_placements_remaining {
            // Since shops cannot receive spirit light, we have to prioritize them
            // for non spirit light placements once we run out of space.
            return self.choose_shop_location();
        }

        match self.reached_needs_placement.pop() {
            None => self.placeholders.pop(),
            Some(index) => {
                self.received_placement.push(index);

                Some(self.needs_placement[index])
            }
        }
    }

    fn choose_shop_location(&mut self) -> Option<&'graph PickupsEntry> {
        trace!(
            logger: self.item_pool.log_capture,
            "{log_index}Forcing placement in a shop to keep space for future spirit light placements",
            log_index = self.log_index
        );

        let reached_needs_placement_shop = self
            .reached_needs_placement
            .iter()
            .position(|index| self.needs_placement[*index].uber_identifier.is_shop());

        let location = match reached_needs_placement_shop {
            None => {
                let placeholder_shop = self
                    .placeholders
                    .iter()
                    .position(|placeholder| placeholder.uber_identifier.is_shop())?;

                self.placeholders.swap_remove(placeholder_shop)
            }
            Some(reached_needs_placement_index) => {
                let needs_placement_index = self
                    .reached_needs_placement
                    .swap_remove(reached_needs_placement_index);

                self.received_placement.push(needs_placement_index);

                self.needs_placement[needs_placement_index]
            }
        };

        Some(location)
    }

    fn choose_spirit_light_location(&mut self) -> Option<&'graph PickupsEntry> {
        match self
            .reached_needs_placement
            .iter()
            .position(|pickup_index| {
                !self.needs_placement[*pickup_index]
                    .uber_identifier
                    .is_shop()
            }) {
            None => {
                let index = self
                    .placeholders
                    .iter()
                    .position(|pickup| !pickup.uber_identifier.is_shop())?;

                Some(self.placeholders.swap_remove(index))
            }
            Some(index) => {
                let pickup_index = self.reached_needs_placement.swap_remove(index);
                self.received_placement.push(pickup_index);

                Some(self.needs_placement[pickup_index])
            }
        }
    }

    pub fn name(&self, command: &CommandVoid) -> CommandString {
        self.output
            .modifiers
            .item_metadata
            .get(command)
            .force_name()
    }

    fn log_name(&self, command: &CommandVoid) -> String {
        self.output
            .modifiers
            .item_metadata
            .get(command)
            .log_name(&self.output.commands)
    }

    fn prepare_remaining_placements(&mut self) {
        self.needs_placement.append(&mut self.placeholders);
        self.needs_placement.shuffle(&mut self.rng);
    }

    fn fill_remaining(&mut self, placement_spoiler: &mut Vec<SpoilerPlacement>) {
        trace!(
            logger: self.item_pool.log_capture,
            "{}Filling remaining locations with spirit light",
            self.log_index
        );

        for pickup in mem::take(&mut self.needs_placement) {
            let is_shop = pickup.uber_identifier.is_shop();

            if is_shop {
                let command = self.backup_gorlek_ore("to avoid placing Spirit Light in a shop");
                self.place_with_simulation(
                    pickup,
                    command,
                    placement_spoiler,
                    |_, world, output| world.add_gorlek_ore(1, output),
                );
            } else {
                let amount = self.spirit_light_provider.take();
                self.place_spirit_light(pickup, amount, placement_spoiler);
            }
        }

        for pickup in mem::take(&mut self.unreachable) {
            trace!(
                logger: self.item_pool.log_capture,
                "{log_index}Placing extra spirit light in unreachable location {location}",
                log_index = self.log_index,
                location = pickup.identifier,
            );

            let amount = self.spirit_light_provider.take_exceed();
            let command = compile::spirit_light(amount.into(), &mut self.rng);
            self.place_without_simulation(pickup, command, placement_spoiler);
        }
    }

    // TODO try to avoid
    fn backup_gorlek_ore(&mut self, reason: &str) -> CommandVoid {
        // TODO the spirit light amount generator will not account for this!
        // Conjuring a gorlek ore will push out a planned spirit light placement
        self.spirit_light_placements_remaining -= 1;

        let command = compile::gorlek_ore();

        warn!(
            logger: self.item_pool.log_capture,
            "{index}Placing more {name} than intended {reason}",
            index = self.log_index,
            name = self.log_name(&command),
        );

        command
    }

    fn place_with_simulation<F>(
        &mut self,
        pickup: &PickupsEntry,
        command: CommandVoid,
        placement_spoiler: &mut Vec<SpoilerPlacement>,
        simulate: F,
    ) where
        F: FnOnce(&CommandVoid, &mut World<'graph, 'settings, 'perf, 'log>, &CommandsOutput),
    {
        trace!(
            logger: self.item_pool.log_capture,
            "{index}Placing {name} at {pickup}",
            index = self.log_index,
            name = self.log_name(&command),
            pickup = pickup.identifier,
        );

        self.write_placement_spoiler(pickup, &command, placement_spoiler);

        self.push_uber_state_event_binding_with_simulation(
            UberStateEvent::pickup(pickup.uber_identifier, pickup.value),
            command,
            simulate,
        );
    }

    fn place_spirit_light(
        &mut self,
        pickup: &PickupsEntry,
        amount: i32,
        placement_spoiler: &mut Vec<SpoilerPlacement>,
    ) {
        // TODO not sure this should need a saturating sub, maybe there's a logic error somewhere
        self.spirit_light_placements_remaining =
            self.spirit_light_placements_remaining.saturating_sub(1);
        let command = compile::spirit_light(amount.into(), &mut self.rng);
        self.place_with_simulation(pickup, command, placement_spoiler, |_, world, output| {
            world.add_spirit_light(amount, output);
        });
    }

    fn place_without_simulation(
        &mut self,
        pickup: &PickupsEntry,
        command: CommandVoid,
        placement_spoiler: &mut Vec<SpoilerPlacement>,
    ) {
        self.place_with_simulation(pickup, command, placement_spoiler, |_, _, _| {});
    }

    fn push_uber_state_event_binding_with_simulation<F>(
        &mut self,
        event: UberStateEvent,
        command: CommandVoid,
        simulate: F,
    ) where
        F: FnOnce(&CommandVoid, &mut World<'graph, 'settings, 'perf, 'log>, &CommandsOutput),
    {
        self.push_event_binding_with_simulation(
            push_uber_state_event_binding(event),
            command,
            simulate,
        );
    }

    fn push_uber_state_event_binding(&mut self, event: UberStateEvent, command: CommandVoid) {
        self.push_uber_state_event_binding_with_simulation(event, command, CommandVoid::simulate);
    }

    fn push_event_binding_with_simulation<FE, FS>(
        &mut self,
        push_event_binding: FE,
        command: CommandVoid,
        simulate: FS,
    ) where
        FE: FnOnce(&mut EventBindings, CommandVoid),
        FS: FnOnce(&CommandVoid, &mut World<'graph, 'settings, 'perf, 'log>, &CommandsOutput),
    {
        simulate(&command, &mut self.world, &self.output.commands);
        push_event_binding(&mut self.output.commands.event_bindings, command);
    }

    fn push_event_binding<F>(&mut self, push_event_binding: F, command: CommandVoid)
    where
        F: FnOnce(&mut EventBindings, CommandVoid),
    {
        self.push_event_binding_with_simulation(push_event_binding, command, CommandVoid::simulate);
    }

    fn write_placement_spoiler(
        &mut self,
        pickup: &PickupsEntry,
        command: &CommandVoid,
        into: &mut Vec<SpoilerPlacement>,
    ) {
        let origin_world_index = self.index;

        into.push(SpoilerPlacement {
            origin_world_index,
            target_world_index: origin_world_index,
            location: NodeSummary::new(pickup),
            item: self.spoiler_item(command),
        });
    }

    fn spoiler_item(&mut self, command: &CommandVoid) -> SpoilerItem {
        SpoilerItem {
            command: Some(command.clone()),
            name: self.log_name(command),
        }
    }

    fn finish(mut self, settings: &UniverseSettings) -> (SeedgenInfo, IntermediateOutput<'log>) {
        // TODO custom icons in snippets
        assert!(
            self.output.assets.icons.is_empty(),
            "custom icons in seedgen aren't supported"
        );

        match self.world.graph.find_node("WillowsEnd.ShriekArena") {
            Ok(shriek_arena) => {
                if !self.world.has_reached(shriek_arena) {
                    warn!(
                        logger: self.item_pool.log_capture,
                        "{log_index}Cannot reach Shriek on these settings!",
                        log_index = self.log_index,
                    );
                }
            }
            Err(err) => warn!(
                logger: self.item_pool.log_capture,
                "{log_index}Cannot check whether Shriek is reachable: {err}",
                log_index = self.log_index,
            ),
        }

        if self.world.fetch_boolean(UberIdentifier::SHRIEK_BARRIER) {
            warn!(
                logger: self.item_pool.log_capture,
                "{log_index}Cannot clear Shriek Barrier on these settings!",
                log_index = self.log_index,
            );
        }

        let spawn = &self.world.graph.nodes[self.world.spawn];
        self.output.preload.spawn = Some(*spawn.position().unwrap());

        self.world.settings.write_output(&mut self.output.preload);

        let seedgen_info = SeedgenInfo::new(
            settings.clone(),
            self.index,
            spawn.identifier().to_string(),
            self.output.modifiers.logical_state_sets.clone(),
        );

        (seedgen_info, self.output)
    }
}

struct OrderingDistribution {
    rng: Pcg64Mcg,
    distribution: Uniform<i8>,
}

impl OrderingDistribution {
    fn new(rng: &mut Pcg64Mcg) -> Self {
        let rng = Pcg64Mcg::from_rng(rng);
        let distribution = Uniform::new_inclusive(-1, 1).unwrap();

        Self { rng, distribution }
    }

    fn sample(&mut self) -> Ordering {
        match self.distribution.sample(&mut self.rng) {
            -1 => Ordering::Less,
            0 => Ordering::Equal,
            1 => Ordering::Greater,
            _ => unreachable!(),
        }
    }
}

fn push_uber_state_event_binding(
    event: UberStateEvent,
) -> impl FnOnce(&mut EventBindings, CommandVoid) {
    move |event_bindings, command| {
        event_bindings.uber_state.insert(UberStateEventBinding {
            event,
            action: command,
        });
    }
}
