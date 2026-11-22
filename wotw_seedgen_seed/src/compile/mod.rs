mod args;
mod command;
mod function;

use std::{collections::hash_map, mem};

use self::command::MemoryUsed;
use crate::assembly::{Command, Events, Trigger, TriggerEvent};
use rustc_hash::FxHashMap;
use wotw_seedgen_data::seed_language::{
    ast::ClientEvent,
    output::{self as input, PlaceholderMap},
};

// TODO dedup functions?

pub struct CompileContext {
    client_events: FxHashMap<ClientEvent, usize>,
    trigger_events: Vec<TriggerEvent>,
    pub command_lookup: Vec<Vec<Command>>,
    placeholder_map: PlaceholderMap,
}

impl CompileContext {
    pub fn new(placeholder_map: PlaceholderMap) -> Self {
        Self {
            client_events: FxHashMap::default(),
            trigger_events: Vec::new(),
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

    pub fn compile_events(&mut self, intermediate_events: input::Events) -> Events {
        for (client_event, commands) in intermediate_events.client {
            let mut commands = commands
                .into_iter()
                .flat_map(|command| command.compile(self).0)
                .collect::<Vec<_>>();

            if !commands.is_empty() {
                match self.client_events.entry(client_event) {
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

        self.trigger_events
            .reserve(intermediate_events.trigger.len());

        for event in intermediate_events.trigger {
            let trigger = event.trigger.compile(self);
            let command = self.compile_into_lookup(event.command);

            self.trigger_events.push(TriggerEvent(trigger, command));
        }

        Events {
            client: mem::take(&mut self.client_events),
            trigger: mem::take(&mut self.trigger_events),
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

impl Compile for input::Trigger {
    type Output = Trigger;

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        match self {
            Self::Binding(uber_identifier) => Trigger::Binding(uber_identifier),
            Self::Condition(command) => Trigger::Condition(command.compile(context)),
        }
    }
}

impl Compile for input::TriggerCondition {
    type Output = usize;

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        context.compile_into_lookup(self.condition)
    }
}
