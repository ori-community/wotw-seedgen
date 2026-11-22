pub use crate::seed_language::ast::ClientEvent;

use super::{CommandBoolean, CommandVoid};
use crate::{
    seed_language::{
        output::CommandsOutput,
        simulate::{Simulate, Simulation},
    },
    EqIgnore, UberIdentifier,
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
    /// Special Client Events
    pub client: ClientEvents,
    /// Events that trigger based on UberState changes
    pub trigger: TriggerEvents,
}

impl Events {
    pub const NONE: Self = Self {
        client: ClientEvents {
            inner: [const { PartiallyOnlySimulation::new() }; ClientEvent::VARIANTS.len()],
        },
        trigger: TriggerEvents::NONE,
    };

    /// Open a scope for only_simulation events.
    /// Everything added until [`Self::end_only_simulation`] will be only_simulation.
    pub fn start_only_simulation(&mut self) {
        for (_, client) in &mut self.client {
            client.start_only_simulation();
        }
        self.trigger.start_only_simulation();
    }

    /// Closes a scope for only_simulation events.
    pub fn end_only_simulation(&mut self) {
        for (_, client) in &mut self.client {
            client.end_only_simulation();
        }
        self.trigger.end_only_simulation();
    }

    /// Purges all only_simulation events.
    /// This will break index references.
    pub fn purge_only_simulation(&mut self) {
        for (_, client) in &mut self.client {
            client.purge_only_simulation();
        }
        self.trigger.purge_only_simulation();
    }
}

impl Index<ClientEvent> for Events {
    type Output = ClientEventCommands;

    fn index(&self, index: ClientEvent) -> &Self::Output {
        &self.client[index]
    }
}

impl IndexMut<ClientEvent> for Events {
    fn index_mut(&mut self, index: ClientEvent) -> &mut Self::Output {
        &mut self.client[index]
    }
}

impl Index<usize> for Events {
    type Output = TriggerEvent;

    fn index(&self, index: usize) -> &Self::Output {
        &self.trigger.inner[index]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClientEvents {
    pub inner: [ClientEventCommands; ClientEvent::VARIANTS.len()],
}

impl Index<ClientEvent> for ClientEvents {
    type Output = ClientEventCommands;

    fn index(&self, index: ClientEvent) -> &Self::Output {
        &self.inner[index as usize]
    }
}

impl IndexMut<ClientEvent> for ClientEvents {
    fn index_mut(&mut self, index: ClientEvent) -> &mut Self::Output {
        &mut self.inner[index as usize]
    }
}

impl IntoIterator for ClientEvents {
    type Item = (ClientEvent, ClientEventCommands);

    type IntoIter = iter::Zip<
        array::IntoIter<ClientEvent, { ClientEvent::VARIANTS.len() }>,
        array::IntoIter<ClientEventCommands, { ClientEvent::VARIANTS.len() }>,
    >;

    fn into_iter(self) -> Self::IntoIter {
        iter::zip(ClientEvent::VARIANTS, self.inner)
    }
}

impl<'a> IntoIterator for &'a ClientEvents {
    type Item = (ClientEvent, &'a ClientEventCommands);

    type IntoIter = iter::Zip<
        array::IntoIter<ClientEvent, { ClientEvent::VARIANTS.len() }>,
        slice::Iter<'a, ClientEventCommands>,
    >;

    fn into_iter(self) -> Self::IntoIter {
        iter::zip(ClientEvent::VARIANTS, &self.inner)
    }
}

impl<'a> IntoIterator for &'a mut ClientEvents {
    type Item = (ClientEvent, &'a mut ClientEventCommands);

    type IntoIter = iter::Zip<
        array::IntoIter<ClientEvent, { ClientEvent::VARIANTS.len() }>,
        slice::IterMut<'a, ClientEventCommands>,
    >;

    fn into_iter(self) -> Self::IntoIter {
        iter::zip(ClientEvent::VARIANTS, &mut self.inner)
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

pub type ClientEventCommands = PartiallyOnlySimulation<CommandVoid>;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TriggerEvents {
    inner: PartiallyOnlySimulation<TriggerEvent>,
    state_map: FxHashMap<UberIdentifier, Vec<usize>>,
}

impl TriggerEvents {
    pub const NONE: Self = Self {
        inner: PartiallyOnlySimulation::new(),
        state_map: FxHashMap::with_hasher(FxBuildHasher),
    };

    /// Initialize with `events` without registering any triggers. The events will be ignored in simulation.
    pub fn from_vec_without_registering(events: Vec<TriggerEvent>) -> Self {
        Self {
            inner: PartiallyOnlySimulation::from_vec(events),
            ..Self::NONE
        }
    }

    /// Get a mutable reference to the underlying events.
    /// Changes may invalidate references, such as for `!only_simulation` and [`Self::get_triggers`].
    pub fn get_mut_without_registering(&mut self) -> &mut Vec<TriggerEvent> {
        &mut self.inner
    }

    /// Insert `event`, registering its triggers to function correctly in simulation.
    ///
    /// Returns the index where `event` was inserted
    pub fn insert(&mut self, event: TriggerEvent) -> usize {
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
    pub fn extend<I: IntoIterator<Item = TriggerEvent>>(&mut self, iter: I) {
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
    pub fn start_only_simulation(&mut self) {
        self.inner.start_only_simulation()
    }

    /// Closes a scope for only_simulation events.
    pub fn end_only_simulation(&mut self) {
        self.inner.end_only_simulation();
    }

    /// Purges all only_simulation events.
    /// This will break index references.
    pub fn purge_only_simulation(&mut self) {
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

impl Deref for TriggerEvents {
    type Target = PartiallyOnlySimulation<TriggerEvent>;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl IntoIterator for TriggerEvents {
    type Item = TriggerEvent;

    type IntoIter = vec::IntoIter<TriggerEvent>;

    fn into_iter(self) -> Self::IntoIter {
        self.inner.into_iter()
    }
}

impl<'a> IntoIterator for &'a TriggerEvents {
    type Item = &'a TriggerEvent;

    type IntoIter = slice::Iter<'a, TriggerEvent>;

    fn into_iter(self) -> Self::IntoIter {
        self.inner.iter()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerEvent {
    /// When to execute `command`
    pub trigger: Trigger,
    /// What to execute then `trigger` fires
    pub command: CommandVoid,
}

/// Trigger for a [`TriggerEvent`]
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
pub enum Trigger {
    /// Trigger on every change to an [`UberIdentifier`]
    Binding(UberIdentifier),
    /// Trigger when the [`TriggerCondition`]'s evaluation changes from `false` to `true`
    Condition(TriggerCondition),
}

impl Trigger {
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
            Trigger::Condition(TriggerCondition { id: _, condition }) => Some(condition),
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
