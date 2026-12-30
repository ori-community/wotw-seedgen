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
            ArithmeticOperator, Command, CommandArea, CommandBoolean, CommandFloat, CommandInteger,
            CommandString, CommandVoid, CommandsOutput, Comparator, Concatenator, ContainedWrites,
            ContainedWritesExt, EqualityComparator, EventBindings, GameEvent, IntermediateOutput,
            IntoConstant, ItemMetadata, ItemMetadataRef, Operation, StringOrPlaceholder,
            UberStateCondition, UberStateEvent, UberStateEventBinding,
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
    let extra_event_bindings = postprocessor.generate_defaults(rng).collect::<Vec<_>>();

    let UniversePostprocessor { pickup_events, .. } = postprocessor;

    for (output, extra_event_bindings) in worlds.iter_mut().zip(extra_event_bindings) {
        let ExtraEventBindings { spawn, uber_state } = extra_event_bindings;

        // Although this also happens in Seed::new, we have to do it before breaking the event binding indices
        output.purge_only_simulation();

        let event_bindings = &mut output.commands.event_bindings;
        pickup_events
            .generate_message_origins(event_bindings.uber_state.get_mut_without_registering());

        event_bindings[GameEvent::Spawn].splice(0..0, spawn);
        // TODO merge?
        event_bindings
            .uber_state
            .get_mut_without_registering()
            .splice(0..0, uber_state);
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
    pickup_events: PickupEvents<'pickups>,
    multiworld_lookup: MultiworldLookup<'output>,
}

struct WorldPostprocessor<'output, 'log> {
    output: &'output IntermediateOutput<'log>,
    pickup_events:
        IndexMap<&'output UberStateEvent, Vec<&'output UberStateEventBinding>, FxBuildHasher>,
}

struct PickupEvents<'pickups> {
    inner: FxHashMap<CommandBoolean, &'pickups PickupsEntry>,
}

#[derive(Default)]
struct MultiworldLookup<'output> {
    inner: FxHashMap<i32, MultiworldEvent<'output>>,
}

struct MultiworldEvent<'output> {
    origin_world_index: usize,
    origin_event: SpawnOrUberStateEvent<'output>,
    target_world_index: usize,
    target_command: &'output CommandVoid,
}

#[derive(Clone, Copy)]
enum SpawnOrUberStateEvent<'output> {
    Spawn,
    UberState(&'output UberStateEvent),
}

impl Display for SpawnOrUberStateEvent<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn => f.write_str("spawn"),
            Self::UberState(event) => event.fmt(f),
        }
    }
}

impl<'output, 'pickups, 'log> UniversePostprocessor<'output, 'pickups, 'log> {
    pub fn new(
        worlds: &'output [&mut IntermediateOutput<'log>],
        pickups: &'pickups Pickups,
    ) -> Self {
        let pickup_events = PickupEvents::new(pickups);
        let multiworld_lookup = MultiworldLookup::new(worlds);
        let worlds = worlds
            .iter()
            .map(|output| WorldPostprocessor::new(output, &pickup_events))
            .collect();

        Self {
            worlds,
            pickup_events,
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
    ) -> impl Iterator<Item = ExtraEventBindings> + use<'s, 'r> {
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

        let mut matches = spawn_and_uber_state_events(&target_world.output.commands.event_bindings)
            .filter(|(_, command)| command_contains(command, item))
            .filter_map(|(event, _)| self.area_of_event(event, target_world_index))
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

    fn area_of_event(
        &self,
        event: SpawnOrUberStateEvent,
        origin_world_index: usize,
    ) -> Option<(usize, Area)> {
        match event {
            SpawnOrUberStateEvent::Spawn => Some((origin_world_index, Area::Spawn)),
            SpawnOrUberStateEvent::UberState(event) => {
                if let Some(id) = event.as_multiworld() {
                    return self
                        .multiworld_lookup
                        .get(&id)
                        .and_then(|multiworld_event| {
                            self.area_of_event(
                                multiworld_event.origin_event,
                                multiworld_event.origin_world_index,
                            )
                        });
                }

                self.pickup_events
                    .get(event)
                    .map(|entry| (origin_world_index, entry.area))
            }
        }
    }

    fn resolve_item_on(&self, event: &UberStateEvent, origin_world_index: usize) -> CommandString {
        self.worlds[origin_world_index].resolve_item_on(event)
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
            .map(|(event, event_bindings)| (&self.pickup_events[event], event_bindings))
            .filter(|(entry, _)| entry.area == area)
            .flat_map(|(entry, event_bindings)| {
                event_bindings
                    .iter()
                    .filter(|event_binding| self.command_contains_any(&event_binding.action, items))
                    .map(move |event_binding| (*event_binding, entry))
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
                    trigger_events: true,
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
    ) -> ExtraEventBindings {
        let mut extra_event_bindings = ExtraEventBindings::default();
        let mut next_spoiler_icon_id = 0usize;

        for (event, event_bindings) in &world.pickup_events {
            let shop_identifier = event.as_condition().and_then(|condition| match condition {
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

            let map_position = self.pickup_events[event].map_position;

            if shop_identifier.is_none() && map_position.is_none() {
                continue;
            }

            let Some(matches) = self.find_metadata(event_bindings, world) else {
                continue;
            };

            if let Some(uber_identifier) = shop_identifier {
                self.generate_shop_defaults(
                    uber_identifier,
                    &matches,
                    price_noise,
                    rng,
                    &mut extra_event_bindings,
                );
            }

            if let Some(map_position) = map_position {
                self.generate_spoiler_defaults(
                    next_spoiler_icon_id,
                    event,
                    map_position,
                    &matches,
                    &mut extra_event_bindings,
                );
                next_spoiler_icon_id += 1;
            }
        }

        extra_event_bindings
    }

    fn find_metadata(
        &self,
        event_bindings: &[&'output UberStateEventBinding],
        origin_world: &WorldPostprocessor<'output, 'log>,
    ) -> Option<MetadataMatches<'output, 'log>> {
        let mut matches = vec![];

        let names = event_bindings.iter().filter_map(|event_binding| {
            let metadata = origin_world
                .output
                .modifiers
                .item_metadata
                .get(&event_binding.action);

            // TODO why the early return here?
            let name = metadata.try_force_name()?;

            matches.push(MetadataMatch {
                metadata,
                commands: &origin_world.output.commands,
            });

            matches.extend(
                event_binding
                    .action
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
        extra_event_bindings: &mut ExtraEventBindings,
    ) {
        let MetadataMatches { name, matches } = matches;

        let prices = matches.iter().filter_map(|item_metadata| {
            item_metadata
                .metadata
                .try_force_shop_price(item_metadata.commands)
        });

        let mut price = multi_price(prices);
        price_noise.add_noise(&mut price, rng);

        extra_event_bindings
            .spawn
            .push(CommandVoid::SetShopItemPrice {
                uber_identifier,
                price,
            });

        if uber_identifier.shop_kind() == ShopKind::Opherlike {
            extra_event_bindings
                .spawn
                .push(CommandVoid::SetShopItemName {
                    uber_identifier,
                    name: name.clone(),
                });

            let description = single_item(
                matches
                    .iter()
                    .filter_map(|item_metadata| item_metadata.metadata.description()),
            )
            .unwrap_or_else(|| random_shop_description(rng).into());

            extra_event_bindings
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
                extra_event_bindings
                    .spawn
                    .push(CommandVoid::SetShopItemIcon {
                        uber_identifier,
                        icon,
                    });
            }
        }
    }

    fn generate_spoiler_defaults(
        &self,
        spoiler_icon_id: usize,
        event: &UberStateEvent,
        map_position: Position,
        matches: &MetadataMatches,
        extra_event_bindings: &mut ExtraEventBindings,
    ) {
        let MetadataMatches { name, matches } = matches;

        let icon = single_item(matches.iter().filter_map(|item_metadata| {
            item_metadata
                .metadata
                .try_force_map_icon(item_metadata.commands)
        }))
        .unwrap_or_default();

        extra_event_bindings
            .spawn
            .push(CommandVoid::SpoilerMapIcon {
                id: spoiler_icon_id,
                icon,
                x: map_position.x.into(),
                y: map_position.y.into(),
                label: name.clone(),
            });

        extra_event_bindings.uber_state.push(UberStateEventBinding {
            event: event.clone(),
            action: CommandVoid::MarkSpoilerMapIconCollected {
                id: spoiler_icon_id,
            },
        });
    }
}

impl<'output, 'log> WorldPostprocessor<'output, 'log> {
    fn new(output: &'output IntermediateOutput<'log>, pickup_eventssss: &PickupEvents) -> Self {
        let mut pickup_events = IndexMap::<_, Vec<_>, FxBuildHasher>::default();

        for event_binding in output
            .commands
            .event_bindings
            .uber_state
            .iter()
            .filter(|event_binding| pickup_eventssss.contains(&event_binding.event))
        {
            pickup_events
                .entry(&event_binding.event)
                .or_default()
                .push(event_binding);
        }

        Self {
            output,
            pickup_events,
        }
    }

    fn resolve_item_on(&self, event: &UberStateEvent) -> CommandString {
        let names = self
            .output
            .commands
            .event_bindings
            .uber_state
            .iter()
            .filter(|event_binding| &event_binding.event == event)
            .filter_map(|event_binding| {
                self.output
                    .modifiers
                    .item_metadata
                    .get(&event_binding.action)
                    .try_force_name()
            });

        multi_name(names).unwrap_or_else(|| "Unknown".into())
    }
}

impl<'pickups> PickupEvents<'pickups> {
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

    fn get(&self, event: &UberStateEvent) -> Option<&PickupsEntry> {
        self.inner.get(event.as_condition()?).copied()
    }

    fn contains(&self, event: &UberStateEvent) -> bool {
        event
            .as_condition()
            .is_some_and(|condition| self.inner.contains_key(condition))
    }

    fn generate_message_origins(&self, event_bindings: &mut [UberStateEventBinding]) {
        for event_binding in event_bindings {
            if let Some(pickup_position) = self
                .get(&event_binding.event)
                .and_then(|entry| entry.position)
            {
                event_binding
                    .action
                    .prepend(CommandVoid::QueuedMessageScopedPickupPosition {
                        x: pickup_position.x.into(),
                        y: pickup_position.y.into(),
                    });
            }
        }
    }
}

impl Index<&UberStateEvent> for PickupEvents<'_> {
    type Output = PickupsEntry;

    fn index(&self, index: &UberStateEvent) -> &Self::Output {
        self.get(index).unwrap()
    }
}

impl<'output> MultiworldLookup<'output> {
    fn new(worlds: &'output [&mut IntermediateOutput]) -> Self {
        let mut multiworld_lookup = Self::default();
        let mut unmatched_events = FxHashMap::default();
        let mut unmatched_commands = FxHashMap::default();

        for (world_index, output) in worlds.iter().enumerate() {
            let event_bindings = &output.commands.event_bindings;

            for (event, command) in spawn_and_uber_state_events(event_bindings) {
                if let SpawnOrUberStateEvent::UberState(event) = event {
                    if let Some(id) = event.as_multiworld() {
                        match unmatched_events.entry(id) {
                            Entry::Occupied(occupied) => {
                                let (origin_world_index, origin_event) = occupied.remove();
                                multiworld_lookup.inner.insert(
                                    id,
                                    MultiworldEvent {
                                        origin_world_index,
                                        origin_event,
                                        target_world_index: world_index,
                                        target_command: command,
                                    },
                                );
                            }
                            Entry::Vacant(_) => {
                                unmatched_commands.insert(id, (world_index, command));
                            }
                        }

                        // a multiworld event is assumed to not also be a multiworld setter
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
                                    origin_event: event,
                                    target_world_index,
                                    target_command,
                                },
                            );
                        }
                        Entry::Vacant(_) => {
                            unmatched_events.insert(id, (world_index, event));
                        }
                    }
                }
            }
        }

        debug_assert!(
            unmatched_events.is_empty(),
            "unmatched multiworld events: {}",
            unmatched_events
                .iter()
                .format_with(", ", |(id, (world_index, event)), f| f(&format_args!(
                    "12|{id}: [{world_index}] {event}"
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
struct ExtraEventBindings {
    spawn: Vec<CommandVoid>,
    uber_state: Vec<UberStateEventBinding>,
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
        self.event_bindings.resolve(context);
        self.lookup.resolve(context);
    }
}

impl ResolvePlaceholders for EventBindings {
    fn resolve(&self, context: &mut ResolveContext) {
        self.client.inner.resolve(context);
        (*self.uber_state).resolve(context);
    }
}

impl ResolvePlaceholders for UberStateEventBinding {
    fn resolve(&self, context: &mut ResolveContext) {
        self.event.resolve(context);
        self.action.resolve(context);
    }
}

impl ResolvePlaceholders for UberStateEvent {
    fn resolve(&self, context: &mut ResolveContext) {
        if let Self::Condition(condition) = self {
            condition.resolve(context);
        }
    }
}

impl ResolvePlaceholders for UberStateCondition {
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
            | Self::IsInShape { .. } => {}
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
                    StringOrPlaceholder::ItemOnPlaceholder(event) => context
                        .postprocessor
                        .resolve_item_on(event, context.world_index),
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
            Self::ShowFreeMessage { fade, sound, .. } => {
                fade.resolve(context);
                sound.resolve(context);
            }
            Self::HideFreeMessage { fade, .. } => fade.resolve(context),
            Self::StoreBoolean { value, .. } => value.resolve(context),
            Self::StoreInteger { value, .. } => value.resolve(context),
            Self::StoreFloat { value, .. } => value.resolve(context),
            Self::SetBoolean { value, .. } => value.resolve(context),
            Self::SetInteger { value, .. } => value.resolve(context),
            Self::SetFloat { value, .. } => value.resolve(context),
            Self::SetString { value, .. } => value.resolve(context),
            Self::CircleShape { x, y, r, .. } => {
                x.resolve(context);
                y.resolve(context);
                r.resolve(context);
            }
            Self::RectangleShape { x1, y1, x2, y2, .. } => {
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
            Self::SpoilerMapIcon { x, y, label, .. } => {
                x.resolve(context);
                y.resolve(context);
                label.resolve(context);
            }
            Self::StatsEntry { label, .. } => label.resolve(context),
            Self::WarpIcon { x, y, .. } => {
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
            | Self::DestroyShape { .. }
            | Self::Save { .. }
            | Self::Equip { .. }
            | Self::Unequip { .. }
            | Self::TriggerGameEvent { .. }
            | Self::TriggerKeybind { .. }
            | Self::EnableServerSync { .. }
            | Self::DisableServerSync { .. }
            | Self::DestroyWarpIcon { .. }
            | Self::SetShopItemIcon { .. }
            | Self::SetWheelItemIcon { .. }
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
    event_bindings: &'output EventBindings,
) -> impl Iterator<Item = (SpawnOrUberStateEvent<'output>, &'output CommandVoid)> {
    event_bindings[GameEvent::Spawn]
        .iter()
        .map(|command| (SpawnOrUberStateEvent::Spawn, command))
        .chain(event_bindings.uber_state.iter().map(|event_binding| {
            (
                SpawnOrUberStateEvent::UberState(&event_binding.event),
                &event_binding.action,
            )
        }))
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
    matches: Vec<(&UberStateEventBinding, &PickupsEntry)>,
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
        .chain(
            matches
                .into_iter()
                .map(|(event_binding, entry)| CommandVoid::If {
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
                                    right: item_metadata.get(&event_binding.action).force_name(), // TODO could this have placeholders again?
                                }),
                            },
                        ],
                    }),
                }),
        )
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
