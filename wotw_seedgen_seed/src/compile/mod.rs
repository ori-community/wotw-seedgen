mod args;
mod command;
mod function;

use std::collections::hash_map;

use self::command::MemoryUsed;
use crate::assembly::{
    Assembly, Command, ShapeCommands, UberStateTrigger, UberStateTriggerMapping, WheelItemCommands,
};
use wotw_seedgen_data::seed_language::output::{self as input, PlaceholderMap};

// TODO dedup functions?

pub struct CompileContext {
    pub assembly: Assembly,
    placeholder_map: PlaceholderMap,
}

impl CompileContext {
    pub fn new(placeholder_map: PlaceholderMap) -> Self {
        Self {
            assembly: Assembly::default(),
            placeholder_map,
        }
    }

    fn compile_into_lookup<I: Compile<Output = (Vec<Command>, MemoryUsed)>>(
        &mut self,
        input: I,
    ) -> usize {
        // TODO are we allowed to ignore memoryused here?
        let (command, _) = input.compile(self);
        self.insert_into_lookup(command)
    }

    fn insert_into_lookup(&mut self, command: Vec<Command>) -> usize {
        if let [Command::Execute(index)] = command.as_slice() {
            return *index;
        }

        let index = self.assembly.command_lookup.len();
        self.assembly.command_lookup.push(command);

        index
    }
}

pub trait Compile {
    type Output;

    fn compile(self, context: &mut CompileContext) -> Self::Output;
}

impl Compile for input::CommandsOutput {
    type Output = ();

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        let Self { events, lookup } = self;
        lookup.compile(context);
        events.compile(context);
    }
}

impl Compile for Vec<input::CommandVoid> {
    type Output = ();

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        context
            .assembly
            .command_lookup
            .resize_with(self.len(), Vec::new);

        for (index, command) in self.into_iter().enumerate() {
            context.assembly.command_lookup[index] = command.compile(context).0;
        }
    }
}

impl Compile for input::Events {
    type Output = ();

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        let Self {
            client,
            shape,
            wheel,
            uber_state,
        } = self;

        client.compile(context);

        context.assembly.triggers.shape = shape
            .into_iter()
            .map(|(id, commands)| (id, commands.compile(context)))
            .collect();

        for ((wheel_id, position), commands) in wheel {
            let commands = commands.compile(context);
            let wheel = context.assembly.triggers.wheel.entry(wheel_id).or_default();
            wheel.insert(position, commands);
        }

        uber_state.compile(context);
    }
}

impl Compile for input::ClientTriggerEvents {
    type Output = ();

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        for (client_trigger, commands) in self {
            let mut commands = commands
                .into_iter()
                .flat_map(|command| command.compile(context).0)
                .collect::<Vec<_>>();

            if !commands.is_empty() {
                match context.assembly.triggers.client.entry(client_trigger) {
                    hash_map::Entry::Occupied(occupied) => {
                        context.assembly.command_lookup[*occupied.get()].append(&mut commands);
                    }
                    hash_map::Entry::Vacant(vacant) => {
                        let index = context.assembly.command_lookup.len();
                        context.assembly.command_lookup.push(commands);
                        vacant.insert(index);
                    }
                }
            }
        }
    }
}

impl Compile for input::ShapeCommands {
    type Output = ShapeCommands;

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        let enter = self.enter.compile(context);
        let leave = self.leave.compile(context);

        ShapeCommands {
            enter: (!enter.is_empty()).then(|| context.insert_into_lookup(enter)),
            leave: (!leave.is_empty()).then(|| context.insert_into_lookup(leave)),
        }
    }
}

impl Compile for input::WheelItemCommands {
    type Output = WheelItemCommands;

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        let ability_1 = self.ability_1.compile(context);
        let ability_2 = self.ability_2.compile(context);
        let ability_3 = self.ability_3.compile(context);

        WheelItemCommands {
            ability_1: (!ability_1.is_empty()).then(|| context.insert_into_lookup(ability_1)),
            ability_2: (!ability_2.is_empty()).then(|| context.insert_into_lookup(ability_2)),
            ability_3: (!ability_3.is_empty()).then(|| context.insert_into_lookup(ability_3)),
        }
    }
}

impl Compile for input::UberStateEvents {
    type Output = ();

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        context.assembly.triggers.uber_state.reserve(self.len());

        for event in self {
            let trigger = event.trigger.compile(context);
            let command = context.compile_into_lookup(event.command);
            context
                .assembly
                .triggers
                .uber_state
                .push(UberStateTriggerMapping(trigger, command));
        }
    }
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

impl Compile for input::PartiallyOnlySimulation<input::CommandVoid> {
    type Output = Vec<Command>;

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        self.into_iter()
            .flat_map(|command| command.compile(context).0)
            .collect()
    }
}
