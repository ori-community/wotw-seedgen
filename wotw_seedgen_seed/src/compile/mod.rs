mod args;
mod command;
mod function;

use std::collections::hash_map;

use self::command::MemoryUsed;
use crate::assembly::{
    Assembly, Instruction, ShapeEventBindings, UberStateEvent, UberStateEventBindings,
    WheelItemEventBindings,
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

    fn compile_into_lookup<I: Compile<Output = (Vec<Instruction>, MemoryUsed)>>(
        &mut self,
        input: I,
    ) -> usize {
        // TODO are we allowed to ignore memoryused here?
        let (instructions, _) = input.compile(self);
        self.insert_into_lookup(instructions)
    }

    fn insert_into_lookup(&mut self, instructions: Vec<Instruction>) -> usize {
        if let [Instruction::Execute(index)] = instructions.as_slice() {
            return *index;
        }

        let index = self.assembly.instructions.len();
        self.assembly.instructions.push(instructions);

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
        let Self {
            event_bindings,
            lookup,
        } = self;
        lookup.compile(context);
        event_bindings.compile(context);
    }
}

impl Compile for Vec<input::CommandVoid> {
    type Output = ();

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        context
            .assembly
            .instructions
            .resize_with(self.len(), Vec::new);

        for (index, command) in self.into_iter().enumerate() {
            context.assembly.instructions[index] = command.compile(context).0;
        }
    }
}

impl Compile for input::EventBindings {
    type Output = ();

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        let Self {
            client,
            shape,
            wheel,
            uber_state,
        } = self;

        client.compile(context);

        context.assembly.event_bindings.shape = shape
            .into_iter()
            .map(|(id, commands)| (id, commands.compile(context)))
            .collect();

        for ((wheel_id, position), commands) in wheel {
            let commands = commands.compile(context);
            let wheel = context
                .assembly
                .event_bindings
                .wheel
                .entry(wheel_id)
                .or_default();
            wheel.insert(position, commands);
        }

        uber_state.compile(context);
    }
}

impl Compile for input::GameEventBindings {
    type Output = ();

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        for (game_event, commands) in self {
            let mut instructions = commands
                .into_iter()
                .flat_map(|command| command.compile(context).0)
                .collect::<Vec<_>>();

            if !instructions.is_empty() {
                match context.assembly.event_bindings.game.entry(game_event) {
                    hash_map::Entry::Occupied(occupied) => {
                        context.assembly.instructions[*occupied.get()].append(&mut instructions);
                    }
                    hash_map::Entry::Vacant(vacant) => {
                        let index = context.assembly.instructions.len();
                        context.assembly.instructions.push(instructions);
                        vacant.insert(index);
                    }
                }
            }
        }
    }
}

impl Compile for input::ShapeCommands {
    type Output = ShapeEventBindings;

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        let enter = self.enter.compile(context);
        let leave = self.leave.compile(context);

        ShapeEventBindings {
            enter: (!enter.is_empty()).then(|| context.insert_into_lookup(enter)),
            leave: (!leave.is_empty()).then(|| context.insert_into_lookup(leave)),
        }
    }
}

impl Compile for input::WheelItemCommands {
    type Output = WheelItemEventBindings;

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        let ability_1 = self.ability_1.compile(context);
        let ability_2 = self.ability_2.compile(context);
        let ability_3 = self.ability_3.compile(context);

        WheelItemEventBindings {
            ability_1: (!ability_1.is_empty()).then(|| context.insert_into_lookup(ability_1)),
            ability_2: (!ability_2.is_empty()).then(|| context.insert_into_lookup(ability_2)),
            ability_3: (!ability_3.is_empty()).then(|| context.insert_into_lookup(ability_3)),
        }
    }
}

impl Compile for input::UberStateEventBindings {
    type Output = ();

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        context
            .assembly
            .event_bindings
            .uber_state
            .reserve(self.len());

        for event_binding in self {
            let event = event_binding.event.compile(context);
            let index = context.compile_into_lookup(event_binding.action);
            context
                .assembly
                .event_bindings
                .uber_state
                .push(UberStateEventBindings(event, index));
        }
    }
}

impl Compile for input::UberStateEvent {
    type Output = UberStateEvent;

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        match self {
            Self::Change(uber_identifier) => UberStateEvent::Change(uber_identifier),
            Self::Condition(condition) => UberStateEvent::Condition(condition.compile(context)),
        }
    }
}

impl Compile for input::UberStateCondition {
    type Output = usize;

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        context.compile_into_lookup(self.condition)
    }
}

impl Compile for input::PartiallyOnlySimulation<input::CommandVoid> {
    type Output = Vec<Instruction>;

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        self.into_iter()
            .flat_map(|command| command.compile(context).0)
            .collect()
    }
}
