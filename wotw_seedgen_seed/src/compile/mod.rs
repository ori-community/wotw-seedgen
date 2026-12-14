mod args;
mod command;
mod function;

use std::{collections::hash_map, mem};

use self::command::MemoryUsed;
use crate::assembly::{Command, Triggers, UberStateTrigger, UberStateTriggerMapping};
use rustc_hash::FxHashMap;
use wotw_seedgen_data::seed_language::{
    ast::ClientTrigger,
    output::{self as input, PlaceholderMap},
};

// TODO dedup functions?

pub struct CompileContext {
    client_triggers: FxHashMap<ClientTrigger, usize>,
    uber_state_triggers: Vec<UberStateTriggerMapping>,
    pub command_lookup: Vec<Vec<Command>>,
    placeholder_map: PlaceholderMap,
}

impl CompileContext {
    pub fn new(placeholder_map: PlaceholderMap) -> Self {
        Self {
            client_triggers: FxHashMap::default(),
            uber_state_triggers: Vec::new(),
            command_lookup: Vec::new(),
            placeholder_map,
        }
    }

    pub fn compile_lookup(&mut self, intermediate_lookup: Vec<input::CommandVoid>) {
        self.command_lookup
            .resize_with(intermediate_lookup.len(), Vec::new);

        for (index, command) in intermediate_lookup.into_iter().enumerate() {
            self.command_lookup[index] = command.compile(self).0;
        }
    }

    pub fn compile_triggers(&mut self, intermediate_events: input::Events) -> Triggers {
        for (client_trigger, commands) in intermediate_events.client {
            let mut commands = commands
                .into_iter()
                .flat_map(|command| command.compile(self).0)
                .collect::<Vec<_>>();

            if !commands.is_empty() {
                match self.client_triggers.entry(client_trigger) {
                    hash_map::Entry::Occupied(occupied) => {
                        self.command_lookup[*occupied.get()].append(&mut commands);
                    }
                    hash_map::Entry::Vacant(vacant) => {
                        let index = self.command_lookup.len();
                        self.command_lookup.push(commands);
                        vacant.insert(index);
                    }
                }
            }
        }

        self.uber_state_triggers
            .reserve(intermediate_events.uber_state.len());

        for event in intermediate_events.uber_state {
            let trigger = event.trigger.compile(self);
            let command = self.compile_into_lookup(event.command);

            self.uber_state_triggers
                .push(UberStateTriggerMapping(trigger, command));
        }

        Triggers {
            client: mem::take(&mut self.client_triggers),
            uber_state: mem::take(&mut self.uber_state_triggers),
        }
    }

    fn compile_into_lookup<I: Compile<Output = (Vec<Command>, MemoryUsed)>>(
        &mut self,
        input: I,
    ) -> usize {
        // TODO are we allowed to ignore memoryused here?
        let (command, _) = input.compile(self);

        if let [Command::Execute(index)] = command.as_slice() {
            return *index;
        }

        let index = self.command_lookup.len();
        self.command_lookup.push(command);

        index
    }
}

pub trait Compile {
    type Output;

    fn compile(self, context: &mut CompileContext) -> Self::Output;
}

impl Compile for input::UberStateTrigger {
    type Output = UberStateTrigger;

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        match self {
            Self::Binding(uber_identifier) => UberStateTrigger::Binding(uber_identifier),
            Self::Condition(command) => UberStateTrigger::Condition(command.compile(context)),
        }
    }
}

impl Compile for input::TriggerCondition {
    type Output = usize;

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        context.compile_into_lookup(self.condition)
    }
}
