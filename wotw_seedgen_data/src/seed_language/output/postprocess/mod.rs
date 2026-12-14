mod price_noise;
#[cfg(test)]
mod tests;

use std::{
    collections::hash_map::Entry,
    fmt::{self, Display},
    ops::{Deref, Index},
};

use crate::{
    assets::{Pickups, PickupsEntry},
    seed_language::{
        compile::ORIGIN_WORLD_STRING,
        output::{
            event::PartiallyOnlySimulation,
            item_metadata::{random_shop_description, single_item, DEFAULT_SHOP_PRICE},
            postprocess::price_noise::PriceNoise,
            ArithmeticOperator, ClientTrigger, Command, CommandArea, CommandBoolean, CommandFloat,
            CommandInteger, CommandString, CommandVoid, CommandsOutput, Comparator, Concatenator,
            ContainedWrites, ContainedWritesExt, EqualityComparator, Events, IntermediateOutput,
            IntoConstant, ItemMetadata, ItemMetadataRef, Operation, StringOrPlaceholder,
            TriggerCondition, UberStateEvent, UberStateTrigger,
        },
    },
    Area, Position, ShopKind, UberIdentifier,
};
use indexmap::IndexMap;
use itertools::Itertools;
use log::warn;
use rand_pcg::Pcg64Mcg;
use rustc_hash::{FxBuildHasher, FxHashMap};

pub fn postprocess(
    worlds: &mut [&mut IntermediateOutput],
    pickups: &Pickups,
    rng: &mut Pcg64Mcg,
) -> Vec<PlaceholderMap> {
    let postprocessor = UniversePostprocessor::new(worlds, pickups);

    let placeholder_maps = postprocessor.resolve_placeholders().collect::<Vec<_>>();
    let extra_events = postprocessor.generate_defaults(rng).collect::<Vec<_>>();

    let UniversePostprocessor {
        pickup_triggers, ..
    } = postprocessor;

    for (output, extra_events) in worlds.iter_mut().zip(extra_events) {
        let ExtraEvents {
            spawn,
            initialize,
            trigger,
        } = extra_events;

        // Although this also happens in Seed::new, we have to do it before breaking the event indices
        output.purge_only_simulation();

        let events = &mut output.commands.events;
        pickup_triggers.generate_message_origins(events.uber_state.get_mut_without_registering());

        events[ClientTrigger::Spawn].splice(0..0, spawn);
        events[ClientTrigger::Initialize].splice(0..0, initialize);
        // TODO merge?
        events
            .uber_state
            .get_mut_without_registering()
            .splice(0..0, trigger);
    }

    placeholder_maps
}

// TODO maybe area_of should be a typed area placeholder?
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlaceholderMap {
    pub strings: FxHashMap<StringOrPlaceholder, CommandString>,
}

struct UniversePostprocessor<'output, 'pickups, 'log> {
    worlds: Vec<WorldPostprocessor<'output, 'log>>,
    pickup_triggers: PickupsTriggers<'pickups>,
    multiworld_lookup: MultiworldLookup<'output>,
}

struct WorldPostprocessor<'output, 'log> {
    output: &'output IntermediateOutput<'log>,
    pickup_events: IndexMap<&'output UberStateTrigger, Vec<&'output UberStateEvent>, FxBuildHasher>,
}

struct PickupsTriggers<'pickups> {
    inner: FxHashMap<CommandBoolean, &'pickups PickupsEntry>,
}

#[derive(Default)]
struct MultiworldLookup<'output> {
    inner: FxHashMap<i32, MultiworldEvent<'output>>,
}

struct MultiworldEvent<'output> {
    origin_world_index: usize,
    origin_trigger: SpawnOrTrigger<'output>,
    target_world_index: usize,
    target_command: &'output CommandVoid,
}

#[derive(Clone, Copy)]
enum SpawnOrTrigger<'output> {
    Spawn,
    Trigger(&'output UberStateTrigger),
}

impl Display for SpawnOrTrigger<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn => f.write_str("spawn"),
            Self::Trigger(trigger) => trigger.fmt(f),
        }
    }
}

impl<'output, 'pickups, 'log> UniversePostprocessor<'output, 'pickups, 'log> {
    pub fn new(
        worlds: &'output [&mut IntermediateOutput<'log>],
        pickups: &'pickups Pickups,
    ) -> Self {
        let pickup_triggers = PickupsTriggers::new(pickups);
        let multiworld_lookup = MultiworldLookup::new(worlds);
        let worlds = worlds
            .iter()
            .map(|output| WorldPostprocessor::new(output, &pickup_triggers))
            .collect();

        Self {
            worlds,
            pickup_triggers,
            multiworld_lookup,
        }
    }

    pub fn resolve_placeholders(&self) -> impl Iterator<Item = PlaceholderMap> + use<'_> {
        (0..self.worlds.len()).map(|world_index| {
            let mut context = ResolveContext::new(self, world_index);

            self.worlds[world_index].output.resolve(&mut context);

            context.placeholder_map
        })
    }

    pub fn generate_defaults<'s, 'r>(
        &'s self,
        rng: &'r mut Pcg64Mcg,
    ) -> impl Iterator<Item = ExtraEvents> + use<'s, 'r> {
        let price_noise = PriceNoise::new();

        self.worlds
            .iter()
            .map(move |world| self.generate_defaults_for(world, &price_noise, rng))
    }

    fn resolve_area_of(&self, item: &CommandVoid, target_world_index: usize) -> CommandString {
        fn command_contains(command: &CommandVoid, item: &CommandVoid) -> bool {
            item == command
                || match command {
                    CommandVoid::Multi { commands } => commands
                        .iter()
                        .any(|command| command_contains(command, item)),
                    _ => false,
                }
        }

        let target_world = &self.worlds[target_world_index];

        let mut matches = spawn_and_uber_state_events(&target_world.output.commands.events)
            .filter(|(_, command)| command_contains(command, item))
            .filter_map(|(trigger, _)| self.area_of_trigger(trigger, target_world_index))
            .map(|(origin_world_index, area)| AreaOfMatch {
                origin_world_index,
                target_world_index,
                area,
            })
            .collect::<Vec<_>>();

        if matches.is_empty() {
            return "Unknown".into();
        }

        matches.sort_unstable_by(|a, b| {
            a.is_multiworld()
                .cmp(&b.is_multiworld())
                .then(a.area.cmp(&b.area))
        });

        matches.into_iter().join(" or ").into()
    }

    fn area_of_trigger(
        &self,
        trigger: SpawnOrTrigger,
        origin_world_index: usize,
    ) -> Option<(usize, Area)> {
        match trigger {
            SpawnOrTrigger::Spawn => Some((origin_world_index, Area::Spawn)),
            SpawnOrTrigger::Trigger(trigger) => {
                if let Some(id) = trigger.as_multiworld() {
                    return self
                        .multiworld_lookup
                        .get(&id)
                        .and_then(|multiworld_event| {
                            self.area_of_trigger(
                                multiworld_event.origin_trigger,
                                multiworld_event.origin_world_index,
                            )
                        });
                }

                self.pickup_triggers
                    .get(trigger)
                    .map(|entry| (origin_world_index, entry.area))
            }
        }
    }

    fn resolve_item_on(
        &self,
        trigger: &UberStateTrigger,
        origin_world_index: usize,
    ) -> CommandString {
        self.worlds[origin_world_index].resolve_item_on(trigger)
    }

    fn resolve_count_in_area(
        &self,
        items: &[CommandVoid],
        area: Area,
        origin_world_index: usize,
    ) -> CommandString {
        let origin_world = &self.worlds[origin_world_index];

        let matches = origin_world
            .pickup_events
            .iter()
            .map(|(trigger, events)| (&self.pickup_triggers[trigger], events))
            .filter(|(entry, _)| entry.area == area)
            .flat_map(|(entry, events)| {
                events
                    .iter()
                    .filter(|event| self.command_contains_any(&event.command, items))
                    .map(move |event| (*event, entry))
            })
            .collect::<Vec<_>>();

        count_in_area_message(matches, &origin_world.output.modifiers.item_metadata)
    }

    fn command_contains_any(&self, command: &CommandVoid, items: &[CommandVoid]) -> bool {
        items.contains(command)
            || match command {
                CommandVoid::Multi { commands } => commands
                    .iter()
                    .any(|command| self.command_contains_any(command, items)),
                CommandVoid::StoreBoolean {
                    uber_identifier,
                    value: CommandBoolean::Constant { value: true },
                    fire_triggers: true,
                } => uber_identifier
                    .as_multiworld()
                    .and_then(|id| self.multiworld_lookup.get(&id))
                    .is_some_and(|multiworld_event| {
                        self.command_contains_any(multiworld_event.target_command, items)
                    }),
                _ => false,
            }
    }

    fn generate_defaults_for(
        &self,
        world: &WorldPostprocessor,
        price_noise: &PriceNoise,
        rng: &mut Pcg64Mcg,
    ) -> ExtraEvents {
        let mut extra_events = ExtraEvents::default();
        let mut next_spoiler_icon_id = 0usize;

        for (trigger, events) in &world.pickup_events {
            let shop_identifier = trigger
                .as_condition()
                .and_then(|condition| match condition {
                    CommandBoolean::FetchBoolean { uber_identifier }
                        if matches!(
                            uber_identifier.shop_kind(),
                            ShopKind::Opherlike | ShopKind::Map
                        ) =>
                    {
                        Some(*uber_identifier)
                    }
                    _ => None,
                });

            let map_position = self.pickup_triggers[trigger].map_position;

            if shop_identifier.is_none() && map_position.is_none() {
                continue;
            }

            let Some(matches) = self.find_metadata(events, world) else {
                continue;
            };

            if let Some(uber_identifier) = shop_identifier {
                self.generate_shop_defaults(
                    uber_identifier,
                    &matches,
                    price_noise,
                    rng,
                    &mut extra_events,
                );
            }

            if let Some(map_position) = map_position {
                self.generate_spoiler_defaults(
                    next_spoiler_icon_id,
                    trigger,
                    map_position,
                    &matches,
                    &mut extra_events,
                );
                next_spoiler_icon_id += 1;
            }
        }

        extra_events
    }

    fn find_metadata(
        &self,
        events: &[&'output UberStateEvent],
        origin_world: &WorldPostprocessor<'output, 'log>,
    ) -> Option<MetadataMatches<'output, 'log>> {
        let mut matches = vec![];

        let names = events.iter().filter_map(|event| {
            let metadata = origin_world
                .output
                .modifiers
                .item_metadata
                .get(&event.command);

            // TODO why the early return here?
            let name = metadata.try_force_name()?;

            matches.push(MetadataMatch {
                metadata,
                commands: &origin_world.output.commands,
            });

            matches.extend(
                event
                    .command
                    .direct_contained_uber_state_writes(&origin_world.output.commands.lookup)
                    .identifiers()
                    .filter_map(UberIdentifier::as_multiworld)
                    .filter_map(|id| self.multiworld_lookup.get(&id))
                    .map(|multiworld_event| {
                        let output = self.worlds[multiworld_event.target_world_index].output;
                        let mut target_command = multiworld_event.target_command;

                        match destructure_target_command(target_command) {
                            None => {
                                warn!(
                                    logger: self.worlds.first().unwrap().output.modifiers.item_metadata.log_capture,
                                    "cannot destructure {target_command} to receive item metadata",
                                );
                            }
                            Some(destructured) => target_command = destructured,
                        }

                        MetadataMatch {
                            metadata: output
                                .modifiers
                                .item_metadata
                                .get(target_command),
                            commands: &output.commands,
                        }
                    }),
            );

            Some(name)
        });

        let name = multi_name(names)?;

        Some(MetadataMatches { name, matches })
    }

    fn generate_shop_defaults(
        &self,
        uber_identifier: UberIdentifier,
        matches: &MetadataMatches,
        price_noise: &PriceNoise,
        rng: &mut Pcg64Mcg,
        extra_events: &mut ExtraEvents,
    ) {
        let MetadataMatches { name, matches } = matches;

        let prices = matches.iter().filter_map(|item_metadata| {
            item_metadata
                .metadata
                .try_force_shop_price(item_metadata.commands)
        });

        let mut price = multi_price(prices);
        price_noise.add_noise(&mut price, rng);

        extra_events.spawn.push(CommandVoid::SetShopItemPrice {
            uber_identifier,
            price,
        });

        if uber_identifier.shop_kind() == ShopKind::Opherlike {
            extra_events.spawn.push(CommandVoid::SetShopItemName {
                uber_identifier,
                name: name.clone(),
            });

            let description = single_item(
                matches
                    .iter()
                    .filter_map(|item_metadata| item_metadata.metadata.description()),
            )
            .unwrap_or_else(|| random_shop_description(rng).into());

            extra_events
                .spawn
                .push(CommandVoid::SetShopItemDescription {
                    uber_identifier,
                    description,
                });

            if let Some(icon) = single_item(matches.iter().filter_map(|item_metadata| {
                item_metadata
                    .metadata
                    .try_force_icon(item_metadata.commands)
            })) {
                extra_events.spawn.push(CommandVoid::SetShopItemIcon {
                    uber_identifier,
                    icon,
                });
            }
        }
    }

    fn generate_spoiler_defaults(
        &self,
        spoiler_icon_id: usize,
        trigger: &UberStateTrigger,
        map_position: Position,
        matches: &MetadataMatches,
        extra_events: &mut ExtraEvents,
    ) {
        let MetadataMatches { name, matches } = matches;

        let icon = single_item(matches.iter().filter_map(|item_metadata| {
            item_metadata
                .metadata
                .try_force_map_icon(item_metadata.commands)
        }))
        .unwrap_or_default();

        extra_events
            .initialize
            .push(CommandVoid::CreateSpoilerMapIcon {
                id: spoiler_icon_id,
                icon,
                x: map_position.x.into(),
                y: map_position.y.into(),
                label: name.clone(),
            });

        extra_events.trigger.push(UberStateEvent {
            trigger: trigger.clone(),
            command: CommandVoid::MarkSpoilerMapIconCollected {
                id: spoiler_icon_id,
            },
        });
    }
}

impl<'output, 'log> WorldPostprocessor<'output, 'log> {
    fn new(output: &'output IntermediateOutput<'log>, pickup_triggers: &PickupsTriggers) -> Self {
        let mut pickup_events = IndexMap::<_, Vec<_>, FxBuildHasher>::default();

        for event in output
            .commands
            .events
            .uber_state
            .iter()
            .filter(|event| pickup_triggers.contains(&event.trigger))
        {
            pickup_events.entry(&event.trigger).or_default().push(event);
        }

        Self {
            output,
            pickup_events,
        }
    }

    fn resolve_item_on(&self, trigger: &UberStateTrigger) -> CommandString {
        let names = self
            .output
            .commands
            .events
            .uber_state
            .iter()
            .filter(|event| &event.trigger == trigger)
            .filter_map(|event| {
                self.output
                    .modifiers
                    .item_metadata
                    .get(&event.command)
                    .try_force_name()
            });

        multi_name(names).unwrap_or_else(|| "Unknown".into())
    }
}

impl<'pickups> PickupsTriggers<'pickups> {
    fn new(pickups: &'pickups Pickups) -> Self {
        Self {
            inner: pickups
                .entries
                .iter()
                .map(|entry| {
                    (
                        CommandBoolean::pickup_condition(entry.uber_identifier, entry.value),
                        entry,
                    )
                })
                .collect(),
        }
    }

    fn get(&self, trigger: &UberStateTrigger) -> Option<&PickupsEntry> {
        self.inner.get(trigger.as_condition()?).copied()
    }

    fn contains(&self, trigger: &UberStateTrigger) -> bool {
        trigger
            .as_condition()
            .is_some_and(|condition| self.inner.contains_key(condition))
    }

    fn generate_message_origins(&self, events: &mut [UberStateEvent]) {
        for event in events {
            if let Some(pickup_position) = self.get(&event.trigger).and_then(|entry| entry.position)
            {
                event
                    .command
                    .prepend(CommandVoid::QueuedMessageScopedPickupPosition {
                        x: pickup_position.x.into(),
                        y: pickup_position.y.into(),
                    });
            }
        }
    }
}

impl Index<&UberStateTrigger> for PickupsTriggers<'_> {
    type Output = PickupsEntry;

    fn index(&self, index: &UberStateTrigger) -> &Self::Output {
        self.get(index).unwrap()
    }
}

impl<'output> MultiworldLookup<'output> {
    fn new(worlds: &'output [&mut IntermediateOutput]) -> Self {
        let mut multiworld_lookup = Self::default();
        let mut unmatched_triggers = FxHashMap::default();
        let mut unmatched_commands = FxHashMap::default();

        for (world_index, output) in worlds.iter().enumerate() {
            let events = &output.commands.events;

            for (trigger, command) in spawn_and_uber_state_events(events) {
                if let SpawnOrTrigger::Trigger(trigger) = trigger {
                    if let Some(id) = trigger.as_multiworld() {
                        match unmatched_triggers.entry(id) {
                            Entry::Occupied(occupied) => {
                                let (origin_world_index, origin_trigger) = occupied.remove();
                                multiworld_lookup.inner.insert(
                                    id,
                                    MultiworldEvent {
                                        origin_world_index,
                                        origin_trigger,
                                        target_world_index: world_index,
                                        target_command: command,
                                    },
                                );
                            }
                            Entry::Vacant(_) => {
                                unmatched_commands.insert(id, (world_index, command));
                            }
                        }

                        // a multiworld trigger is assumed to not also be a multiworld setter
                        continue;
                    }
                }

                for id in command
                    .direct_contained_uber_state_writes(&output.commands.lookup)
                    .identifiers()
                    .filter_map(UberIdentifier::as_multiworld)
                {
                    match unmatched_commands.entry(id) {
                        Entry::Occupied(occupied) => {
                            let (target_world_index, target_command) = occupied.remove();
                            multiworld_lookup.inner.insert(
                                id,
                                MultiworldEvent {
                                    origin_world_index: world_index,
                                    origin_trigger: trigger,
                                    target_world_index,
                                    target_command,
                                },
                            );
                        }
                        Entry::Vacant(_) => {
                            unmatched_triggers.insert(id, (world_index, trigger));
                        }
                    }
                }
            }
        }

        debug_assert!(
            unmatched_triggers.is_empty(),
            "unmatched multiworld triggers: {}",
            unmatched_triggers
                .iter()
                .format_with(", ", |(id, (world_index, trigger)), f| f(&format_args!(
                    "12|{id}: [{world_index}] {trigger}"
                )))
        );
        debug_assert!(
            unmatched_commands.is_empty(),
            "unmatched multiworld commands: {}",
            unmatched_commands
                .iter()
                .format_with(", ", |(id, (world_index, command)), f| f(&format_args!(
                    "12|{id}: [{world_index}] {command}"
                )))
        );

        multiworld_lookup
    }
}

impl<'output> Deref for MultiworldLookup<'output> {
    type Target = FxHashMap<i32, MultiworldEvent<'output>>;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

struct MetadataMatches<'output, 'log> {
    name: CommandString,
    matches: Vec<MetadataMatch<'output, 'log>>,
}

struct MetadataMatch<'output, 'log> {
    metadata: ItemMetadataRef<'output, 'output, 'log>,
    commands: &'output CommandsOutput,
}

#[derive(Default)]
struct ExtraEvents {
    spawn: Vec<CommandVoid>,
    initialize: Vec<CommandVoid>,
    trigger: Vec<UberStateEvent>,
}

// TODO maybe this adds stats tracking?
trait ResolvePlaceholders {
    fn resolve(&self, context: &mut ResolveContext);
}

struct ResolveContext<'postprocessor, 'output, 'pickups, 'log> {
    postprocessor: &'postprocessor UniversePostprocessor<'output, 'pickups, 'log>,
    world_index: usize,
    placeholder_map: PlaceholderMap,
}

impl<'postprocessor, 'output, 'pickups, 'log>
    ResolveContext<'postprocessor, 'output, 'pickups, 'log>
{
    fn new(
        postprocessor: &'postprocessor UniversePostprocessor<'output, 'pickups, 'log>,
        world_index: usize,
    ) -> Self {
        Self {
            postprocessor,
            world_index,
            placeholder_map: PlaceholderMap::default(),
        }
    }
}

impl<T: ResolvePlaceholders> ResolvePlaceholders for Vec<T> {
    fn resolve(&self, context: &mut ResolveContext) {
        for t in self {
            t.resolve(context);
        }
    }
}

impl<T: ResolvePlaceholders, const N: usize> ResolvePlaceholders for [T; N] {
    fn resolve(&self, context: &mut ResolveContext) {
        for t in self {
            t.resolve(context);
        }
    }
}

impl<T: ResolvePlaceholders> ResolvePlaceholders for Option<T> {
    fn resolve(&self, context: &mut ResolveContext) {
        if let Some(t) = self {
            t.resolve(context);
        }
    }
}

impl<Item: ResolvePlaceholders, Operator> ResolvePlaceholders for Operation<Item, Operator> {
    fn resolve(&self, context: &mut ResolveContext) {
        self.left.resolve(context);
        self.right.resolve(context);
    }
}

impl<T: ResolvePlaceholders> ResolvePlaceholders for PartiallyOnlySimulation<T> {
    fn resolve(&self, context: &mut ResolveContext) {
        (**self).resolve(context);
    }
}

impl ResolvePlaceholders for IntermediateOutput<'_> {
    fn resolve(&self, context: &mut ResolveContext) {
        self.commands.resolve(context);
    }
}

impl ResolvePlaceholders for CommandsOutput {
    fn resolve(&self, context: &mut ResolveContext) {
        self.events.resolve(context);
        self.lookup.resolve(context);
    }
}

impl ResolvePlaceholders for Events {
    fn resolve(&self, context: &mut ResolveContext) {
        self.client.inner.resolve(context);
        (*self.uber_state).resolve(context);
    }
}

impl ResolvePlaceholders for UberStateEvent {
    fn resolve(&self, context: &mut ResolveContext) {
        self.trigger.resolve(context);
        self.command.resolve(context);
    }
}

impl ResolvePlaceholders for UberStateTrigger {
    fn resolve(&self, context: &mut ResolveContext) {
        if let Self::Condition(condition) = self {
            condition.resolve(context);
        }
    }
}

impl ResolvePlaceholders for TriggerCondition {
    fn resolve(&self, context: &mut ResolveContext) {
        self.condition.resolve(context);
    }
}

impl ResolvePlaceholders for Command {
    fn resolve(&self, context: &mut ResolveContext) {
        match self {
            Self::Boolean(command) => command.resolve(context),
            Self::Integer(command) => command.resolve(context),
            Self::Float(command) => command.resolve(context),
            Self::String(command) => command.resolve(context),
            Self::Area(command) => command.resolve(context),
            Self::Void(command) => command.resolve(context),
        }
    }
}

impl ResolvePlaceholders for CommandBoolean {
    fn resolve(&self, context: &mut ResolveContext) {
        match self {
            Self::Multi { commands, last } => {
                commands.resolve(context);
                last.resolve(context);
            }
            Self::CompareBoolean { operation } => operation.resolve(context),
            Self::CompareInteger { operation } => operation.resolve(context),
            Self::CompareFloat { operation } => operation.resolve(context),
            Self::CompareString { operation } => operation.resolve(context),
            Self::CompareArea { operation } => operation.resolve(context),
            Self::LogicOperation { operation } => operation.resolve(context),
            Self::IsInCircle { x, y, r } => {
                x.resolve(context);
                y.resolve(context);
                r.resolve(context);
            }
            Self::IsInRectangle { x1, y1, x2, y2 } => {
                x1.resolve(context);
                y1.resolve(context);
                x2.resolve(context);
                y2.resolve(context);
            }
            Self::StringContains { haystack, needle } => {
                haystack.resolve(context);
                needle.resolve(context);
            }
            Self::Constant { .. }
            | Self::FunctionArgument { .. }
            | Self::FetchBoolean { .. }
            | Self::GetBoolean { .. }
            | Self::IsInPositionTrigger { .. } => {}
        }
    }
}

impl ResolvePlaceholders for CommandInteger {
    fn resolve(&self, context: &mut ResolveContext) {
        match self {
            Self::Multi { commands, last } => {
                commands.resolve(context);
                last.resolve(context);
            }
            Self::Arithmetic { operation } => operation.resolve(context),
            Self::FromFloat { float } => float.resolve(context),
            Self::StringLength { string } => string.resolve(context),
            Self::Constant { .. }
            | Self::FunctionArgument { .. }
            | Self::FetchInteger { .. }
            | Self::GetInteger { .. } => {}
        }
    }
}

impl ResolvePlaceholders for CommandFloat {
    fn resolve(&self, context: &mut ResolveContext) {
        match self {
            Self::Multi { commands, last } => {
                commands.resolve(context);
                last.resolve(context);
            }
            Self::Arithmetic { operation } => operation.resolve(context),
            Self::FromInteger { integer } => integer.resolve(context),
            Self::Constant { .. }
            | Self::FunctionArgument { .. }
            | Self::FetchFloat { .. }
            | Self::GetFloat { .. } => {}
        }
    }
}

impl ResolvePlaceholders for CommandString {
    fn resolve(&self, context: &mut ResolveContext) {
        match self {
            Self::Constant { value } => {
                if context.placeholder_map.strings.contains_key(value) {
                    return;
                }

                let resolved = match value {
                    StringOrPlaceholder::Value(_) => return,
                    StringOrPlaceholder::AreaOfPlaceholder(item) => context
                        .postprocessor
                        .resolve_area_of(item, context.world_index),
                    StringOrPlaceholder::ItemOnPlaceholder(trigger) => context
                        .postprocessor
                        .resolve_item_on(trigger, context.world_index),
                    StringOrPlaceholder::CountInAreaPlaceholder(items, area) => context
                        .postprocessor
                        .resolve_count_in_area(items, *area, context.world_index),
                };

                context
                    .placeholder_map
                    .strings
                    .insert(value.clone(), resolved);
            }
            Self::Multi { commands, last } => {
                commands.resolve(context);
                last.resolve(context);
            }
            Self::Concatenate { operation } => {
                operation.resolve(context);
            }
            Self::FromBoolean { boolean } => boolean.resolve(context),
            Self::FromInteger { integer } => integer.resolve(context),
            Self::FromFloat { float } => float.resolve(context),
            Self::FunctionArgument { .. } | Self::GetString { .. } | Self::WorldName { .. } => {}
        }
    }
}

impl ResolvePlaceholders for CommandArea {
    fn resolve(&self, context: &mut ResolveContext) {
        match self {
            Self::Multi { commands, last } => {
                commands.resolve(context);
                last.resolve(context);
            }
            Self::Constant { .. } | Self::PlayerArea {} | Self::MapFocusedArea {} => {}
        }
    }
}

impl ResolvePlaceholders for CommandVoid {
    fn resolve(&self, context: &mut ResolveContext) {
        match self {
            Self::Multi { commands } => commands.resolve(context),
            Self::CallFunction {
                booleans,
                integers,
                floats,
                strings,
                ..
            } => {
                booleans.resolve(context);
                integers.resolve(context);
                floats.resolve(context);
                strings.resolve(context);
            }
            Self::If { condition, command } => {
                condition.resolve(context);
                command.resolve(context);
            }
            Self::QueuedMessage {
                message, timeout, ..
            } => {
                message.resolve(context);
                timeout.resolve(context);
            }
            Self::QueuedMessageScopedPickupPosition { x, y } => {
                x.resolve(context);
                y.resolve(context);
            }
            Self::FreeMessage { message, .. } => message.resolve(context),
            Self::MessageText { message, .. } => message.resolve(context),
            Self::MessageTimeout { timeout, .. } => timeout.resolve(context),
            Self::MessageBackground { background, .. } => background.resolve(context),
            Self::FreeMessagePosition { x, y, .. } => {
                x.resolve(context);
                y.resolve(context);
            }
            Self::FreeMessageShow { fade, sound, .. } => {
                fade.resolve(context);
                sound.resolve(context);
            }
            Self::FreeMessageHide { fade, .. } => fade.resolve(context),
            Self::StoreBoolean { value, .. } => value.resolve(context),
            Self::StoreInteger { value, .. } => value.resolve(context),
            Self::StoreFloat { value, .. } => value.resolve(context),
            Self::SetBoolean { value, .. } => value.resolve(context),
            Self::SetInteger { value, .. } => value.resolve(context),
            Self::SetFloat { value, .. } => value.resolve(context),
            Self::SetString { value, .. } => value.resolve(context),
            Self::PositionTriggerCircle { x, y, r, .. } => {
                x.resolve(context);
                y.resolve(context);
                r.resolve(context);
            }
            Self::PositionTriggerRectangle { x1, y1, x2, y2, .. } => {
                x1.resolve(context);
                y1.resolve(context);
                x2.resolve(context);
                y2.resolve(context);
            }
            Self::SaveAt { x, y, .. } => {
                x.resolve(context);
                y.resolve(context);
            }
            Self::Warp { x, y } => {
                x.resolve(context);
                y.resolve(context);
            }
            Self::InstantWarp { x, y } => {
                x.resolve(context);
                y.resolve(context);
            }
            Self::CreateSpoilerMapIcon { x, y, label, .. } => {
                x.resolve(context);
                y.resolve(context);
                label.resolve(context);
            }
            Self::CreateStatsEntry { label, .. } => label.resolve(context),
            Self::CreateWarpIcon { x, y, .. } => {
                x.resolve(context);
                y.resolve(context);
            }
            Self::SetWarpIconLabel { label, .. } => label.resolve(context),
            Self::SetShopItemPrice { price, .. } => price.resolve(context),
            Self::SetShopItemName { name, .. } => name.resolve(context),
            Self::SetShopItemDescription { description, .. } => description.resolve(context),
            Self::SetShopItemHidden { hidden, .. } => hidden.resolve(context),
            Self::SetShopItemLocked { locked, .. } => locked.resolve(context),
            Self::SetWheelItemName { name, .. } => name.resolve(context),
            Self::SetWheelItemDescription { description, .. } => description.resolve(context),
            Self::SetWheelItemColor {
                red,
                green,
                blue,
                alpha,
                ..
            } => {
                red.resolve(context);
                green.resolve(context);
                blue.resolve(context);
                alpha.resolve(context);
            }
            Self::SetWheelPinned { pinned, .. } => pinned.resolve(context),
            Self::SetTrialHint { text, .. } => text.resolve(context),
            Self::DebugLog { message } => message.resolve(context),
            Self::DealEnemyDamage { amount } => amount.resolve(context),
            Self::ForceDealEnemyDamage { amount } => amount.resolve(context),
            Self::DefineTimer { .. }
            | Self::FreeMessageUninitialized { .. }
            | Self::MessageDestroy { .. }
            | Self::FreeMessageAlignment { .. }
            | Self::FreeMessageHorizontalAnchor { .. }
            | Self::FreeMessageVerticalAnchor { .. }
            | Self::FreeMessageBoxWidth { .. }
            | Self::FreeMessageCoordinateSystem { .. }
            | Self::PositionTriggerDestroy { .. }
            | Self::PositionTriggerEnterCallback { .. }
            | Self::PositionTriggerLeaveCallback { .. }
            | Self::Save { .. }
            | Self::Equip { .. }
            | Self::Unequip { .. }
            | Self::FireClientTrigger { .. }
            | Self::TriggerKeybind { .. }
            | Self::EnableServerSync { .. }
            | Self::DisableServerSync { .. }
            | Self::DestroyWarpIcon { .. }
            | Self::SetShopItemIcon { .. }
            | Self::SetWheelItemIcon { .. }
            | Self::SetWheelItemAction { .. }
            | Self::DestroyWheelItem { .. }
            | Self::SwitchWheel { .. }
            | Self::ResetAllWheels {}
            | Self::CloseMenu {}
            | Self::CloseWeaponWheel {}
            | Self::MarkSpoilerMapIconCollected { .. } => {}
        }
    }
}

struct AreaOfMatch {
    origin_world_index: usize,
    target_world_index: usize,
    area: Area,
}

impl AreaOfMatch {
    fn is_multiworld(&self) -> bool {
        self.origin_world_index != self.target_world_index
    }
}

impl Display for AreaOfMatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.origin_world_index != self.target_world_index {
            write!(f, "<world>{}</>'s ", self.origin_world_index)?;
        }

        write!(f, "{}", self.area)
    }
}

fn spawn_and_uber_state_events<'output>(
    events: &'output Events,
) -> impl Iterator<Item = (SpawnOrTrigger<'output>, &'output CommandVoid)> {
    events[ClientTrigger::Spawn]
        .iter()
        .map(|command| (SpawnOrTrigger::Spawn, command))
        .chain(
            events
                .uber_state
                .iter()
                .map(|event| (SpawnOrTrigger::Trigger(&event.trigger), &event.command)),
        )
}

fn destructure_target_command(target_command: &CommandVoid) -> Option<&CommandVoid> {
    let CommandVoid::Multi { commands } = target_command else {
        return None;
    };

    let [CommandVoid::SetString {
        id: ORIGIN_WORLD_STRING,
        ..
    }, target_command, CommandVoid::SetString {
        id: ORIGIN_WORLD_STRING,
        ..
    }] = commands.as_slice()
    else {
        return None;
    };

    Some(target_command)
}

fn multi_name<I>(names: I) -> Option<CommandString>
where
    I: IntoIterator<Item = CommandString>,
{
    const TRANSPARENT_AND: &str = "<hex_ffffffaa>and</>";
    let names = names.into_iter();

    let (acc, const_acc) =
        names
            .into_iter()
            .fold((None, String::new()), |(acc, const_acc), name| {
                match name.into_constant() {
                    Ok(name) => {
                        let const_acc = if const_acc.is_empty() {
                            name
                        } else {
                            format!("{const_acc} {TRANSPARENT_AND} {name}")
                        };

                        (acc, const_acc)
                    }
                    Err(name) => {
                        let acc = match acc {
                            None => name,
                            Some(acc) => CommandString::from(Operation {
                                left: CommandString::from(Operation {
                                    left: acc,
                                    operator: Concatenator::Concat,
                                    right: format!(" {TRANSPARENT_AND} ").into(),
                                }),
                                operator: Concatenator::Concat,
                                right: name,
                            }),
                        };

                        (Some(acc), const_acc)
                    }
                }
            });

    let multi_name = match (acc, const_acc.is_empty()) {
        (None, false) => const_acc.into(),
        (None, true) => return None,
        (Some(acc), false) => CommandString::from(Operation {
            left: acc,
            operator: Concatenator::Concat,
            right: format!(" {TRANSPARENT_AND} {const_acc}").into(),
        }),
        (Some(acc), true) => acc,
    };

    Some(multi_name)
}

fn multi_price<I>(prices: I) -> CommandInteger
where
    I: IntoIterator<Item = CommandInteger>,
{
    let (acc, const_acc) =
        prices
            .into_iter()
            .fold((None, 0), |(acc, const_acc), price| {
                match price.into_constant() {
                    Ok(price) => (acc, const_acc + price),
                    Err(price) => match acc {
                        None => (Some(price), const_acc),
                        Some(acc) => (
                            Some(CommandInteger::from(Operation {
                                left: acc,
                                operator: ArithmeticOperator::Add,
                                right: price,
                            })),
                            const_acc,
                        ),
                    },
                }
            });

    match (acc, const_acc) {
        (None, 0) => DEFAULT_SHOP_PRICE.into(),
        (None, const_acc) => const_acc.into(),
        (Some(acc), 0) => acc,
        (Some(acc), const_acc) => CommandInteger::from(Operation {
            left: acc,
            operator: ArithmeticOperator::Add,
            right: const_acc.into(),
        }),
    }
}

fn count_in_area_message(
    matches: Vec<(&UberStateEvent, &PickupsEntry)>,
    item_metadata: &ItemMetadata,
) -> CommandString {
    if matches.is_empty() {
        return "$0/0$".into();
    }

    // TODO optimization for 1 match?

    const MESSAGE: usize = 2;
    const COUNT: usize = 2;
    const COLOR: usize = 3;

    let len = matches.len();

    CommandString::Multi {
        commands: [
            CommandVoid::SetInteger {
                id: COUNT,
                value: 0.into(),
            },
            CommandVoid::SetString {
                id: MESSAGE,
                value: "".into(),
            },
        ]
        .into_iter()
        .chain(matches.into_iter().map(|(event, entry)| CommandVoid::If {
            condition: CommandBoolean::pickup_condition(entry.uber_identifier, entry.value),
            command: Box::new(CommandVoid::Multi {
                commands: vec![
                    CommandVoid::SetInteger {
                        id: COUNT,
                        value: CommandInteger::from(Operation {
                            left: CommandInteger::GetInteger { id: COUNT },
                            operator: ArithmeticOperator::Add,
                            right: 1.into(),
                        }),
                    },
                    CommandVoid::If {
                        condition: CommandBoolean::from(Operation {
                            left: CommandString::GetString { id: MESSAGE },
                            operator: EqualityComparator::Equal,
                            right: "".into(),
                        }),
                        command: Box::new(CommandVoid::SetString {
                            id: MESSAGE,
                            value: ": ".into(),
                        }),
                    },
                    CommandVoid::If {
                        condition: CommandBoolean::from(Operation {
                            left: CommandString::GetString { id: MESSAGE },
                            operator: EqualityComparator::NotEqual,
                            right: ": ".into(),
                        }),
                        command: Box::new(CommandVoid::SetString {
                            id: MESSAGE,
                            value: CommandString::from(Operation {
                                left: CommandString::GetString { id: MESSAGE },
                                operator: Concatenator::Concat,
                                right: ", ".into(),
                            }),
                        }),
                    },
                    CommandVoid::SetString {
                        id: MESSAGE,
                        value: CommandString::from(Operation {
                            left: CommandString::GetString { id: MESSAGE },
                            operator: Concatenator::Concat,
                            // TODO non-breaking spaces?
                            right: item_metadata.get(&event.command).force_name(), // TODO could this have placeholders again?
                        }),
                    },
                ],
            }),
        }))
        .chain([
            CommandVoid::SetString {
                id: COLOR,
                value: "".into(),
            },
            CommandVoid::If {
                condition: CommandBoolean::from(Operation {
                    left: CommandInteger::GetInteger { id: COUNT },
                    operator: Comparator::Equal,
                    right: (len as i32).into(),
                }),
                command: Box::new(CommandVoid::SetString {
                    id: COLOR,
                    value: "$".into(),
                }),
            },
        ])
        .collect(),
        last: Box::new(CommandString::from(Operation {
            left: CommandString::GetString { id: COLOR },
            operator: Concatenator::Concat,
            right: CommandString::from(Operation {
                left: CommandString::FromInteger {
                    integer: Box::new(CommandInteger::GetInteger { id: COUNT }),
                },
                operator: Concatenator::Concat,
                right: CommandString::from(Operation {
                    left: format!("/{len}").into(),
                    operator: Concatenator::Concat,
                    right: CommandString::from(Operation {
                        left: CommandString::GetString { id: COLOR },
                        operator: Concatenator::Concat,
                        right: CommandString::GetString { id: MESSAGE },
                    }),
                }),
            }),
        })),
    }
}
