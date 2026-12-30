use super::{command::MemoryUsed, Compile};
use crate::{assembly::Instruction, compile::CompileContext};
use wotw_seedgen_data::seed_language::{
    compile::ARG_MEMORY,
    output::{CommandArea, CommandBoolean, CommandFloat, CommandInteger, CommandString},
};

pub struct Args<'a> {
    context: &'a mut CompileContext,
    args: Vec<Arg>,
    args_in_progress: Vec<ArgDestination>,
}

impl<'a> Args<'a> {
    pub fn new(context: &'a mut CompileContext) -> Self {
        Self {
            context,
            args: Vec::new(),
            args_in_progress: Vec::new(),
        }
    }

    fn arg(mut self, arg_destination: ArgDestination, arg: (Vec<Instruction>, MemoryUsed)) -> Self {
        self.args.push(Arg::new(arg_destination, arg));
        self
    }

    pub fn boolean(self, index: usize, arg: CommandBoolean) -> Self {
        let arg = arg.compile(self.context);
        self.arg(ArgDestination::Boolean(index), arg)
    }

    pub fn integer(self, index: usize, arg: CommandInteger) -> Self {
        let arg = arg.compile(self.context);
        self.arg(ArgDestination::Integer(index), arg)
    }

    pub fn float(self, index: usize, arg: CommandFloat) -> Self {
        let arg = arg.compile(self.context);
        self.arg(ArgDestination::Float(index), arg)
    }

    pub fn string(self, index: usize, arg: CommandString) -> Self {
        let arg = arg.compile(self.context);
        self.arg(ArgDestination::String(index), arg)
    }

    pub fn area(self, index: usize, arg: CommandArea) -> Self {
        let arg = arg.compile(self.context);
        self.arg(ArgDestination::Integer(index), arg)
    }

    pub fn call(
        mut self,
        instruction: Instruction,
        used: MemoryUsed,
    ) -> (Vec<Instruction>, MemoryUsed) {
        self.build_overwrite_relations();
        let mut call_builder = CallBuilder::new(&self);

        while let Some(index) = self.select_next_arg() {
            self.commit_arg(index, &mut call_builder);
        }

        call_builder.finish(instruction, used)
    }

    pub fn call_multiple<I>(
        self,
        instructions: I,
        used: MemoryUsed,
    ) -> (Vec<Instruction>, MemoryUsed)
    where
        I: IntoIterator<Item = Instruction>,
    {
        let mut iter = instructions.into_iter();

        let mut out = self.call(iter.next().unwrap(), used);

        out.0.extend(iter);

        out
    }

    fn total_memory_used(&self) -> MemoryUsed {
        self.args.iter().fold(MemoryUsed::ZERO, |mut total, arg| {
            total.combine(arg.compile_output.1.clone());
            arg.destination.reserve(&mut total);
            total
        })
    }

    fn select_next_arg(&self) -> Option<usize> {
        self.args
            .iter()
            .enumerate()
            .min_by_key(|(_, arg)| arg.gets_overwritten_by.len())
            .map(|(index, _)| index)
    }

    fn build_overwrite_relations(&mut self) {
        for index in 0..self.args.len() {
            let arg = &self.args[index];
            self.args[index].gets_overwritten_by = self
                .args
                .iter()
                .filter(|other_arg| {
                    arg.destination != other_arg.destination
                        && arg
                            .destination
                            .gets_overwritten(&other_arg.compile_output.1)
                })
                .map(|other_arg| other_arg.destination)
                .collect();
        }
    }

    fn commit_arg(&mut self, index: usize, call_builder: &mut CallBuilder) {
        let mut arg = self.args.swap_remove(index);
        let mut may_copy_directly = true;

        self.args_in_progress.push(arg.destination);

        for overwriting_arg_destination in arg.gets_overwritten_by {
            if let Some(index) = self
                .args
                .iter()
                .position(|arg| arg.destination == overwriting_arg_destination)
            {
                self.commit_arg(index, call_builder);
            } else if self.args_in_progress.contains(&overwriting_arg_destination) {
                may_copy_directly = false;
            }
        }

        self.args_in_progress.pop();

        call_builder.out.append(&mut arg.compile_output.0);
        if may_copy_directly {
            call_builder.copy_directly(arg.destination);
        } else {
            call_builder.copy_with_intermediate(arg.destination);
        }
    }
}

struct Arg {
    destination: ArgDestination,
    compile_output: (Vec<Instruction>, MemoryUsed),
    gets_overwritten_by: Vec<ArgDestination>,
}

impl Arg {
    fn new(destination: ArgDestination, compile_output: (Vec<Instruction>, MemoryUsed)) -> Self {
        Self {
            destination,
            compile_output,
            gets_overwritten_by: Vec::new(),
        }
    }
}

struct CallBuilder {
    out: Vec<Instruction>,
    final_instructions: Vec<Instruction>,
    total_memory_used: MemoryUsed,
}

impl CallBuilder {
    fn new(args: &Args) -> Self {
        Self {
            out: vec![],
            final_instructions: vec![],
            total_memory_used: args.total_memory_used(),
        }
    }

    fn copy_directly(&mut self, arg_destination: ArgDestination) {
        self.out.extend(arg_destination.copy_directly());
    }

    fn copy_with_intermediate(&mut self, arg_destination: ArgDestination) {
        let (copy_away, copy_back) =
            arg_destination.copy_with_intermediate(&mut self.total_memory_used);
        self.out.push(copy_away);
        self.final_instructions.push(copy_back);
    }

    fn finish(
        mut self,
        instruction: Instruction,
        used: MemoryUsed,
    ) -> (Vec<Instruction>, MemoryUsed) {
        self.out.append(&mut self.final_instructions);
        self.out.push(instruction);

        self.total_memory_used.combine(used);

        (self.out, self.total_memory_used)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum ArgDestination {
    Boolean(usize),
    Integer(usize),
    Float(usize),
    String(usize),
}

impl ArgDestination {
    fn reserve(&self, memory_used: &mut MemoryUsed) {
        match self {
            ArgDestination::Boolean(index) => {
                memory_used.boolean = usize::max(memory_used.boolean, *index + 1);
            }
            ArgDestination::Integer(index) => {
                memory_used.integer = usize::max(memory_used.integer, *index + 1);
            }
            ArgDestination::Float(index) => {
                memory_used.float = usize::max(memory_used.float, *index + 1);
            }
            ArgDestination::String(index) => {
                memory_used.string = usize::max(memory_used.string, *index + 1);
            }
        }
    }

    fn gets_overwritten(&self, memory_used: &MemoryUsed) -> bool {
        match self {
            ArgDestination::Boolean(index) => memory_used.boolean > *index,
            ArgDestination::Integer(index) => memory_used.integer > *index,
            ArgDestination::Float(index) => memory_used.float > *index,
            ArgDestination::String(index) => memory_used.string > *index,
        }
    }

    fn copy_directly(self) -> Option<Instruction> {
        match self {
            ArgDestination::Boolean(index) => {
                (index > 0).then_some(Instruction::CopyBoolean(0, index))
            }
            ArgDestination::Integer(index) => {
                (index > 0).then_some(Instruction::CopyInteger(0, index))
            }
            ArgDestination::Float(index) => (index > 0).then_some(Instruction::CopyFloat(0, index)),
            ArgDestination::String(index) => {
                (index > 0).then_some(Instruction::CopyString(0, index))
            }
        }
    }

    fn copy_with_intermediate(
        self,
        total_memory_used: &mut MemoryUsed,
    ) -> (Instruction, Instruction) {
        let (used, instruction, index): (_, fn(_, _) -> _, _) = match self {
            ArgDestination::Boolean(index) => (
                &mut total_memory_used.boolean,
                Instruction::CopyBoolean,
                index,
            ),
            ArgDestination::Integer(index) => (
                &mut total_memory_used.integer,
                Instruction::CopyInteger,
                index,
            ),
            ArgDestination::Float(index) => {
                (&mut total_memory_used.float, Instruction::CopyFloat, index)
            }
            ArgDestination::String(index) => (
                &mut total_memory_used.string,
                Instruction::CopyString,
                index,
            ),
        };

        assert!(
            *used < ARG_MEMORY,
            "failed to compile overly complex expression"
        );

        let copies = (instruction(0, *used), instruction(*used, index));

        *used += 1;

        copies
    }
}
