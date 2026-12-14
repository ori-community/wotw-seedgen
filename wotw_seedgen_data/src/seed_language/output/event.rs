pub use crate::seed_language::ast::ClientTrigger;

use super::{CommandBoolean, CommandVoid};
use crate::{
    seed_language::{
        output::CommandsOutput,
        simulate::{Simulate, Simulation},
    },
    EqIgnore, UberIdentifier, WheelItemPosition,
};
use rustc_hash::{FxBuildHasher, FxHashMap};
use serde::{Deserialize, Serialize};
use std::{
    array, iter,
    ops::{Deref, DerefMut, Index, IndexMut, Range},
    slice, vec,
};
use utoipa::ToSchema;

/// The main event (:badumtsss:)
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Events {
    /// Special Client Triggers
    pub client: ClientTriggerEvents,
    /// Shape enter or leave triggers
    pub shape: FxHashMap<usize, ShapeCommands>,
    /// Wheel item triggers
    pub wheel: FxHashMap<(usize, WheelItemPosition), WheelItemCommands>,
    /// Triggers that fire based on UberState changes
    pub uber_state: UberStateEvents,
}

impl Events {
    pub const NONE: Self = Self {
        client: ClientTriggerEvents {
            inner: [const { PartiallyOnlySimulation::new() }; ClientTrigger::VARIANTS.len()],
        },
        shape: FxHashMap::with_hasher(FxBuildHasher),
        wheel: FxHashMap::with_hasher(FxBuildHasher),
        uber_state: UberStateEvents::NONE,
    };

    pub fn shape(&mut self, id: usize) -> &mut ShapeCommands {
        self.shape.entry(id).or_insert_with(|| {
            let mut shape_commands = ShapeCommands::default();

            if self.uber_state.is_in_only_simulation() {
                shape_commands.start_only_simulation();
            }

            shape_commands
        })
    }

    pub fn wheel(&mut self, id: usize, position: WheelItemPosition) -> &mut WheelItemCommands {
        self.wheel.entry((id, position)).or_insert_with(|| {
            let mut wheel_commands = WheelItemCommands::default();

            if self.uber_state.is_in_only_simulation() {
                wheel_commands.start_only_simulation();
            }

            wheel_commands
        })
    }

    /// Open a scope for only_simulation events.
    /// Everything added until [`Self::end_only_simulation`] will be only_simulation.
    pub fn start_only_simulation(&mut self) {
        self.modify_only_simulation_commands(PartiallyOnlySimulation::start_only_simulation);
        self.uber_state.start_only_simulation();
    }

    /// Closes a scope for only_simulation events.
    pub fn end_only_simulation(&mut self) {
        self.modify_only_simulation_commands(PartiallyOnlySimulation::end_only_simulation);
        self.uber_state.end_only_simulation();
    }

    /// Purges all only_simulation events.
    /// This will break index references.
    pub fn purge_only_simulation(&mut self) {
        self.modify_only_simulation_commands(PartiallyOnlySimulation::purge_only_simulation);
        self.uber_state.purge_only_simulation();
    }

    fn modify_only_simulation_commands<F>(&mut self, mut f: F)
    where
        F: FnMut(&mut PartiallyOnlySimulation<CommandVoid>),
    {
        for client in &mut self.client.inner.iter_mut() {
            f(client);
        }

        for shape in self.shape.values_mut() {
            let ShapeCommands { enter, leave } = shape;

            f(enter);
            f(leave);
        }

        for wheel in self.wheel.values_mut() {
            let WheelItemCommands {
                ability_1,
                ability_2,
                ability_3,
            } = wheel;

            f(ability_1);
            f(ability_2);
            f(ability_3);
        }
    }
}

impl Index<ClientTrigger> for Events {
    type Output = PartiallyOnlySimulation<CommandVoid>;

    fn index(&self, index: ClientTrigger) -> &Self::Output {
        &self.client[index]
    }
}

impl IndexMut<ClientTrigger> for Events {
    fn index_mut(&mut self, index: ClientTrigger) -> &mut Self::Output {
        &mut self.client[index]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClientTriggerEvents {
    pub inner: [PartiallyOnlySimulation<CommandVoid>; ClientTrigger::VARIANTS.len()],
}

impl Index<ClientTrigger> for ClientTriggerEvents {
    type Output = PartiallyOnlySimulation<CommandVoid>;

    fn index(&self, index: ClientTrigger) -> &Self::Output {
        &self.inner[index as usize]
    }
}

impl IndexMut<ClientTrigger> for ClientTriggerEvents {
    fn index_mut(&mut self, index: ClientTrigger) -> &mut Self::Output {
        &mut self.inner[index as usize]
    }
}

impl IntoIterator for ClientTriggerEvents {
    type Item = (ClientTrigger, PartiallyOnlySimulation<CommandVoid>);

    type IntoIter = iter::Zip<
        array::IntoIter<ClientTrigger, { ClientTrigger::VARIANTS.len() }>,
        array::IntoIter<PartiallyOnlySimulation<CommandVoid>, { ClientTrigger::VARIANTS.len() }>,
    >;

    fn into_iter(self) -> Self::IntoIter {
        iter::zip(ClientTrigger::VARIANTS, self.inner)
    }
}

impl<'a> IntoIterator for &'a ClientTriggerEvents {
    type Item = (ClientTrigger, &'a PartiallyOnlySimulation<CommandVoid>);

    type IntoIter = iter::Zip<
        array::IntoIter<ClientTrigger, { ClientTrigger::VARIANTS.len() }>,
        slice::Iter<'a, PartiallyOnlySimulation<CommandVoid>>,
    >;

    fn into_iter(self) -> Self::IntoIter {
        iter::zip(ClientTrigger::VARIANTS, &self.inner)
    }
}

impl<'a> IntoIterator for &'a mut ClientTriggerEvents {
    type Item = (ClientTrigger, &'a mut PartiallyOnlySimulation<CommandVoid>);

    type IntoIter = iter::Zip<
        array::IntoIter<ClientTrigger, { ClientTrigger::VARIANTS.len() }>,
        slice::IterMut<'a, PartiallyOnlySimulation<CommandVoid>>,
    >;

    fn into_iter(self) -> Self::IntoIter {
        iter::zip(ClientTrigger::VARIANTS, &mut self.inner)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShapeCommands {
    pub enter: PartiallyOnlySimulation<CommandVoid>,
    pub leave: PartiallyOnlySimulation<CommandVoid>,
}

impl ShapeCommands {
    fn start_only_simulation(&mut self) {
        let Self { enter, leave } = self;

        enter.start_only_simulation();
        leave.start_only_simulation();
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WheelItemCommands {
    pub ability_1: PartiallyOnlySimulation<CommandVoid>,
    pub ability_2: PartiallyOnlySimulation<CommandVoid>,
    pub ability_3: PartiallyOnlySimulation<CommandVoid>,
}

impl WheelItemCommands {
    fn start_only_simulation(&mut self) {
        let Self {
            ability_1,
            ability_2,
            ability_3,
        } = self;

        ability_1.start_only_simulation();
        ability_2.start_only_simulation();
        ability_3.start_only_simulation();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartiallyOnlySimulation<T> {
    inner: Vec<T>,
    only_simulation: Vec<Range<usize>>,
}

impl<T> PartiallyOnlySimulation<T> {
    pub const fn new() -> Self {
        Self {
            inner: Vec::new(),
            only_simulation: Vec::new(),
        }
    }

    /// Initialize with `events` without registering any triggers. The events will be ignored in simulation.
    pub const fn from_vec(inner: Vec<T>) -> Self {
        Self {
            inner,
            only_simulation: Vec::new(),
        }
    }

    /// Open a scope for only_simulation events.
    /// Everything added until [`Self::end_only_simulation`] will be only_simulation.
    /// Scopes cannot be nested.
    pub fn start_only_simulation(&mut self) {
        debug_assert!(!self.is_in_only_simulation());

        self.only_simulation.push(self.inner.len()..usize::MAX);
    }

    /// Closes a scope for only_simulation events.
    pub fn end_only_simulation(&mut self) {
        let range = self
            .only_simulation
            .last_mut()
            .expect("end_only_simulation should not be called without start_only_simulation");

        if range.start == self.inner.len() {
            self.only_simulation.pop();
        } else {
            range.end = self.inner.len();
        }
    }

    /// Purges all only_simulation events.
    pub fn purge_only_simulation(&mut self) {
        for range in self.only_simulation.drain(..).rev() {
            self.inner.drain(range);
        }
    }

    /// Returns whether there is currently an only_simulation scope open
    pub fn is_in_only_simulation(&self) -> bool {
        self.only_simulation
            .last()
            .is_some_and(|last| last.end == usize::MAX)
    }

    /// Returns whether `index` is only_simulation
    pub fn only_simulation_contains(&self, index: usize) -> bool {
        for range in self.only_simulation.iter().rev() {
            if index >= range.end {
                return false;
            }
            if index >= range.start {
                return true;
            }
        }

        false
    }

    pub fn into_inner(self) -> Vec<T> {
        self.inner
    }
}

impl<T> Deref for PartiallyOnlySimulation<T> {
    type Target = Vec<T>;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl<T> DerefMut for PartiallyOnlySimulation<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

impl<T> Default for PartiallyOnlySimulation<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> IntoIterator for PartiallyOnlySimulation<T> {
    type Item = T;

    type IntoIter = vec::IntoIter<T>;

    fn into_iter(self) -> Self::IntoIter {
        self.inner.into_iter()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UberStateEvents {
    inner: PartiallyOnlySimulation<UberStateEvent>,
    state_map: FxHashMap<UberIdentifier, Vec<usize>>,
}

impl UberStateEvents {
    pub const NONE: Self = Self {
        inner: PartiallyOnlySimulation::new(),
        state_map: FxHashMap::with_hasher(FxBuildHasher),
    };

    /// Initialize with `events` without registering any triggers. The events will be ignored in simulation.
    pub fn from_vec_without_registering(events: Vec<UberStateEvent>) -> Self {
        Self {
            inner: PartiallyOnlySimulation::from_vec(events),
            ..Self::NONE
        }
    }

    /// Get a mutable reference to the underlying events.
    /// Changes may invalidate references, such as for `!only_simulation` and [`Self::get_triggers`].
    pub fn get_mut_without_registering(&mut self) -> &mut Vec<UberStateEvent> {
        &mut self.inner
    }

    /// Insert `event`, registering its triggers to function correctly in simulation.
    ///
    /// Returns the index where `event` was inserted
    pub fn insert(&mut self, event: UberStateEvent) -> usize {
        let reads = event.trigger.contained_reads().collect::<Vec<_>>();

        let mut reads_iter = reads.iter();
        let Some(&read) = reads_iter.next() else {
            drop(reads_iter);
            let index = self.inner.len();
            self.inner.push(event);
            return index;
        };

        let is_in_only_simulation = self.inner.is_in_only_simulation();
        let merge_index = self
            .last_trigger_index(read, is_in_only_simulation)
            .filter(|&index| {
                self.inner[index].trigger == event.trigger
                    && reads_iter.all(|&read| {
                        self.last_trigger_index(read, is_in_only_simulation) == Some(index)
                    })
            });

        let index = match merge_index {
            None => {
                let index = self.inner.len();
                self.inner.push(event);
                index
            }
            Some(merge_index) => {
                self.inner[merge_index].command.append(event.command);
                merge_index
            }
        };

        for read in reads {
            self.state_map.entry(read).or_default().push(index);
        }

        index
    }

    /// Extend from `iter`, registering all triggers to function correctly in simulation.
    pub fn extend<I: IntoIterator<Item = UberStateEvent>>(&mut self, iter: I) {
        for event in iter {
            self.insert(event);
        }
    }

    pub fn get_triggers(&self, uber_identifier: UberIdentifier) -> &[usize] {
        match self.state_map.get(&uber_identifier) {
            None => &[],
            Some(triggers) => triggers,
        }
    }

    /// Open a scope for only_simulation events.
    /// Everything added until [`Self::end_only_simulation`] will be only_simulation.
    fn start_only_simulation(&mut self) {
        self.inner.start_only_simulation()
    }

    /// Closes a scope for only_simulation events.
    fn end_only_simulation(&mut self) {
        self.inner.end_only_simulation();
    }

    /// Purges all only_simulation events.
    /// This will break index references.
    fn purge_only_simulation(&mut self) {
        self.inner.purge_only_simulation();
    }

    fn last_trigger_index(
        &self,
        read: UberIdentifier,
        is_in_only_simulation: bool,
    ) -> Option<usize> {
        let index = *self.state_map.get(&read)?.last()?;
        let last_trigger_is_only_simulation = self.inner.only_simulation_contains(index);
        (is_in_only_simulation == last_trigger_is_only_simulation).then_some(index)
    }
}

impl Deref for UberStateEvents {
    type Target = PartiallyOnlySimulation<UberStateEvent>;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl IntoIterator for UberStateEvents {
    type Item = UberStateEvent;

    type IntoIter = vec::IntoIter<UberStateEvent>;

    fn into_iter(self) -> Self::IntoIter {
        self.inner.into_iter()
    }
}

impl<'a> IntoIterator for &'a UberStateEvents {
    type Item = &'a UberStateEvent;

    type IntoIter = slice::Iter<'a, UberStateEvent>;

    fn into_iter(self) -> Self::IntoIter {
        self.inner.iter()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UberStateEvent {
    /// When to execute `command`
    pub trigger: UberStateTrigger,
    /// What to execute then `trigger` fires
    pub command: CommandVoid,
}

/// Trigger for an [`UberStateEvent`]
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
pub enum UberStateTrigger {
    /// Trigger on every change to an [`UberIdentifier`]
    Binding(UberIdentifier),
    /// Trigger when the [`TriggerCondition`]'s evaluation changes from `false` to `true`
    Condition(TriggerCondition),
}

impl UberStateTrigger {
    pub fn pickup_trigger(uber_identifier: UberIdentifier, value: Option<i32>) -> Self {
        Self::Condition(TriggerCondition::new(CommandBoolean::pickup_condition(
            uber_identifier,
            value,
        )))
    }

    pub const fn multiworld(id: i32) -> Self {
        Self::Binding(UberIdentifier::multiworld(id))
    }

    pub const fn as_multiworld(&self) -> Option<i32> {
        match self {
            Self::Binding(uber_identifier) => uber_identifier.as_multiworld(),
            _ => None,
        }
    }

    pub const fn as_condition(&self) -> Option<&CommandBoolean> {
        match self {
            UberStateTrigger::Condition(TriggerCondition { id: _, condition }) => Some(condition),
            _ => None,
        }
    }

    pub(crate) fn register<S: Simulation>(&mut self, event_index: usize, simulation: &mut S) {
        simulation
            .uber_states_mut()
            .register_trigger(self, event_index);

        if let Self::Condition(condition) = self {
            condition.register(simulation);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TriggerCondition {
    #[schema(value_type = Option<usize>)]
    pub id: EqIgnore<Option<usize>>,
    pub condition: CommandBoolean,
}

impl TriggerCondition {
    pub const fn new(condition: CommandBoolean) -> Self {
        Self {
            id: EqIgnore(None),
            condition,
        }
    }

    pub(crate) fn register<S: Simulation>(&mut self, simulation: &mut S) {
        let initial_value = self.condition.simulate(simulation, &CommandsOutput::NONE);
        let id = simulation.condition_values().register(initial_value);
        self.id = EqIgnore(Some(id));
    }
}
