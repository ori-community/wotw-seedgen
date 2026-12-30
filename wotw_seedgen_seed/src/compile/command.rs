use std::fmt::Display;

use super::{args::Args, Compile, CompileContext};
use crate::assembly::Instruction;
use crate::compile::function::FunctionCompiler;
use log::trace;
use wotw_seedgen_data::seed_language::output::{
    self as input, AsConstant, CommandFloat, CommandVoid, Comparator, EqualityComparator,
};
use wotw_seedgen_data::UberIdentifier;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryUsed {
    pub boolean: usize,
    pub integer: usize,
    pub float: usize,
    pub string: usize,
}

impl MemoryUsed {
    pub const ZERO: Self = Self {
        boolean: 0,
        integer: 0,
        float: 0,
        string: 0,
    };

    pub const ONE_BOOLEAN: Self = Self {
        boolean: 1,
        integer: 0,
        float: 0,
        string: 0,
    };

    pub const ONE_INTEGER: Self = Self {
        boolean: 0,
        integer: 1,
        float: 0,
        string: 0,
    };

    pub const ONE_FLOAT: Self = Self {
        boolean: 0,
        integer: 0,
        float: 1,
        string: 0,
    };

    pub const ONE_STRING: Self = Self {
        boolean: 0,
        integer: 0,
        float: 0,
        string: 1,
    };

    pub fn combine(&mut self, other: Self) {
        self.boolean = usize::max(self.boolean, other.boolean);
        self.integer = usize::max(self.integer, other.integer);
        self.float = usize::max(self.float, other.float);
        self.string = usize::max(self.string, other.string);
    }
}

impl Compile for input::Command {
    type Output = (Vec<Instruction>, MemoryUsed);

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        match self {
            Self::Boolean(command) => command.compile(context),
            Self::Integer(command) => command.compile(context),
            Self::Float(command) => command.compile(context),
            Self::String(command) => command.compile(context),
            Self::Area(command) => command.compile(context),
            Self::Void(command) => command.compile(context),
        }
    }
}

impl Compile for input::CommandBoolean {
    type Output = (Vec<Instruction>, MemoryUsed);

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        trace_compile_non_constant(&self);

        match self {
            Self::Constant { value } => (
                vec![Instruction::SetBoolean(value)],
                MemoryUsed::ONE_BOOLEAN,
            ),
            Self::FunctionArgument { index } => (
                vec![Instruction::StackCopyBoolean(index)],
                MemoryUsed::ONE_BOOLEAN,
            ),
            Self::Multi { commands, last } => multi_with_return(commands, *last, context),
            Self::CompareBoolean { operation } => Args::new(context)
                .boolean(0, operation.left)
                .boolean(1, operation.right)
                .call(
                    Instruction::CompareBoolean(operation.operator),
                    MemoryUsed::ONE_BOOLEAN,
                ),
            Self::CompareInteger { operation } => Args::new(context)
                .integer(0, operation.left)
                .integer(1, operation.right)
                .call(
                    Instruction::CompareInteger(operation.operator),
                    MemoryUsed::ONE_BOOLEAN,
                ),
            Self::CompareFloat { operation } => Args::new(context)
                .float(0, operation.left)
                .float(1, operation.right)
                .call(
                    Instruction::CompareFloat(operation.operator),
                    MemoryUsed::ONE_BOOLEAN,
                ),
            Self::CompareString { operation } => Args::new(context)
                .string(0, operation.left)
                .string(1, operation.right)
                .call(
                    Instruction::CompareString(operation.operator),
                    MemoryUsed::ONE_BOOLEAN,
                ),
            Self::CompareArea { operation } => Args::new(context)
                .area(0, operation.left)
                .area(1, operation.right)
                .call(
                    Instruction::CompareInteger(match operation.operator {
                        EqualityComparator::Equal => Comparator::Equal,
                        EqualityComparator::NotEqual => Comparator::NotEqual,
                    }),
                    MemoryUsed::ONE_BOOLEAN,
                ),
            Self::LogicOperation { operation } => Args::new(context)
                .boolean(0, operation.left)
                .boolean(1, operation.right)
                .call(
                    Instruction::LogicOperation(operation.operator),
                    MemoryUsed::ONE_BOOLEAN,
                ),
            Self::FetchBoolean { uber_identifier } => (
                vec![Instruction::FetchBoolean(uber_identifier)],
                MemoryUsed::ONE_BOOLEAN,
            ),
            Self::GetBoolean { id } => (
                vec![Instruction::CopyBoolean(id, 0)],
                MemoryUsed::ONE_BOOLEAN,
            ),
            Self::IsInCircle { x, y, r } => Args::new(context)
                .float(0, *x)
                .float(1, *y)
                .float(2, *r)
                .call(Instruction::IsInRectangle, MemoryUsed::ONE_BOOLEAN),
            Self::IsInShape { id } => (vec![Instruction::IsInShape(id)], MemoryUsed::ONE_BOOLEAN),
            Self::IsInRectangle { x1, y1, x2, y2 } => Args::new(context)
                .float(0, *x1)
                .float(1, *y1)
                .float(2, *x2)
                .float(3, *y2)
                .call(Instruction::IsInRectangle, MemoryUsed::ONE_BOOLEAN),
            Self::StringContains { haystack, needle } => Args::new(context)
                .string(0, *haystack)
                .string(1, *needle)
                .call(Instruction::StringContains, MemoryUsed::ONE_BOOLEAN),
        }
    }
}

impl Compile for input::CommandInteger {
    type Output = (Vec<Instruction>, MemoryUsed);

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        trace_compile_non_constant(&self);

        match self {
            Self::Constant { value } => (
                vec![Instruction::SetInteger(value)],
                MemoryUsed::ONE_INTEGER,
            ),
            Self::FunctionArgument { index } => (
                vec![Instruction::StackCopyInteger(index)],
                MemoryUsed::ONE_INTEGER,
            ),
            Self::Multi { commands, last } => multi_with_return(commands, *last, context),
            Self::Arithmetic { operation } => Args::new(context)
                .integer(0, operation.left)
                .integer(1, operation.right)
                .call(
                    Instruction::ArithmeticInteger(operation.operator),
                    MemoryUsed::ONE_INTEGER,
                ),
            Self::FetchInteger { uber_identifier } => (
                vec![Instruction::FetchInteger(uber_identifier)],
                MemoryUsed::ONE_INTEGER,
            ),
            Self::GetInteger { id } => (
                vec![Instruction::CopyInteger(id, 0)],
                MemoryUsed::ONE_INTEGER,
            ),
            // TODO don't implicitely round
            Self::FromFloat { float } => {
                let mut instructions = Args::new(context)
                    .float(0, *float)
                    .call(Instruction::Round, MemoryUsed::ONE_INTEGER);
                instructions.0.push(Instruction::FloatToInteger);
                instructions
            }
            Self::StringLength { string } => Args::new(context)
                .string(0, *string)
                .call(Instruction::StringLength, MemoryUsed::ONE_INTEGER),
        }
    }
}

impl Compile for input::CommandFloat {
    type Output = (Vec<Instruction>, MemoryUsed);

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        trace_compile_non_constant(&self);

        match self {
            Self::Constant { value } => (
                vec![Instruction::SetFloat(value.into())],
                MemoryUsed::ONE_FLOAT,
            ),
            Self::FunctionArgument { index } => (
                vec![Instruction::StackCopyFloat(index)],
                MemoryUsed::ONE_FLOAT,
            ),
            Self::Multi { commands, last } => multi_with_return(commands, *last, context),
            Self::Arithmetic { operation } => Args::new(context)
                .float(0, operation.left)
                .float(1, operation.right)
                .call(
                    Instruction::ArithmeticFloat(operation.operator),
                    MemoryUsed::ONE_FLOAT,
                ),
            Self::FetchFloat { uber_identifier } => (
                vec![Instruction::FetchFloat(uber_identifier)],
                MemoryUsed::ONE_FLOAT,
            ),
            Self::GetFloat { id } => (vec![Instruction::CopyFloat(id, 0)], MemoryUsed::ONE_FLOAT),
            Self::FromInteger { integer } => Args::new(context)
                .integer(0, *integer)
                .call(Instruction::IntegerToFloat, MemoryUsed::ONE_FLOAT),
        }
    }
}

impl Compile for input::CommandString {
    type Output = (Vec<Instruction>, MemoryUsed);

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        trace_compile_non_constant(&self);

        match self {
            Self::Constant { value } => value.compile(context),
            Self::FunctionArgument { index } => (
                vec![Instruction::StackCopyString(index)],
                MemoryUsed::ONE_STRING,
            ),
            Self::Multi { commands, last } => multi_with_return(commands, *last, context),
            Self::Concatenate { operation } => Args::new(context)
                .string(0, operation.left)
                .string(1, operation.right)
                .call(Instruction::Concatenate, MemoryUsed::ONE_STRING),
            Self::GetString { id } => {
                (vec![Instruction::CopyString(id, 0)], MemoryUsed::ONE_STRING)
            }
            Self::WorldName { index } => {
                (vec![Instruction::WorldName(index)], MemoryUsed::ONE_STRING)
            }
            Self::FromBoolean { boolean } => Args::new(context)
                .boolean(0, *boolean)
                .call(Instruction::BooleanToString, MemoryUsed::ONE_STRING),
            Self::FromInteger { integer } => Args::new(context)
                .integer(0, *integer)
                .call(Instruction::IntegerToString, MemoryUsed::ONE_STRING),
            Self::FromFloat { float } => Args::new(context)
                .float(0, *float)
                .call(Instruction::FloatToString, MemoryUsed::ONE_STRING),
        }
    }
}

impl Compile for input::StringOrPlaceholder {
    type Output = (Vec<Instruction>, MemoryUsed);

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        match self {
            Self::Value(value) => (vec![Instruction::SetString(value)], MemoryUsed::ONE_STRING),
            other => context
                .placeholder_map
                .strings
                .get(&other)
                .unwrap_or_else(|| panic!("unresolved string placeholder"))
                .clone()
                .compile(context),
        }
    }
}

impl Compile for input::CommandArea {
    type Output = (Vec<Instruction>, MemoryUsed);

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        trace_compile_non_constant(&self);

        match self {
            Self::Constant { value } => (
                vec![Instruction::SetInteger(value as i32)],
                MemoryUsed::ONE_INTEGER,
            ),
            Self::Multi { commands, last } => multi_with_return(commands, *last, context),
            Self::PlayerArea {} => (
                vec![Instruction::FetchInteger(UberIdentifier::PLAYER_AREA)],
                MemoryUsed::ONE_INTEGER,
            ),
            Self::MapFocusedArea {} => (
                vec![Instruction::FetchInteger(UberIdentifier::MAP_FOCUSED_AREA)],
                MemoryUsed::ONE_INTEGER,
            ),
        }
    }
}

impl Compile for input::CommandVoid {
    type Output = (Vec<Instruction>, MemoryUsed);

    fn compile(self, context: &mut CompileContext) -> Self::Output {
        trace!("compiling {self}");

        match self {
            Self::Multi { commands } => multi(commands, context),
            Self::CallFunction {
                booleans,
                integers,
                floats,
                strings,
                index,
            } => {
                let len = booleans.len() + integers.len() + floats.len() + strings.len();

                if len == 0 {
                    return (vec![Instruction::Execute(index)], MemoryUsed::ZERO);
                }

                let mut function = FunctionCompiler::new(context);

                let mut arg_index = 0;

                for boolean in booleans {
                    function.boolean(arg_index, boolean);
                    arg_index += 1;
                }

                for integer in integers {
                    function.integer(arg_index, integer);
                    arg_index += 1;
                }

                for float in floats {
                    function.float(arg_index, float);
                    arg_index += 1;
                }

                for string in strings {
                    function.string(arg_index, string);
                    arg_index += 1;
                }

                function.finish(index)
            }
            Self::If { condition, command } => {
                let index = context.compile_into_lookup(*command);
                Args::new(context)
                    .boolean(0, condition)
                    .call(Instruction::ExecuteIf(index), MemoryUsed::ZERO)
            }
            Self::DefineTimer { toggle, timer } => (
                vec![Instruction::DefineTimer(toggle, timer)],
                MemoryUsed::ZERO,
            ),
            Self::QueuedMessage {
                id,
                priority,
                message,
                timeout,
            } => Args::new(context)
                .string(0, message)
                .float(
                    0,
                    timeout.unwrap_or(CommandFloat::Constant { value: (4.).into() }),
                ) // TODO what's the default timeout
                .call(Instruction::MessageQueued(id, priority), MemoryUsed::ZERO),
            Self::QueuedMessageScopedPickupPosition { x, y } => {
                Args::new(context).float(0, x).float(1, y).call(
                    Instruction::MessageQueuedScopedPickupPosition,
                    MemoryUsed::ZERO,
                )
            }
            Self::FreeMessage { id, message } => {
                const USED: MemoryUsed = MemoryUsed {
                    boolean: 2,
                    ..MemoryUsed::ZERO
                };

                if message.as_constant().is_some_and(String::is_empty) {
                    (
                        vec![
                            Instruction::MessageFree(id),
                            Instruction::SetBoolean(true),
                            Instruction::CopyBoolean(0, 1),
                            Instruction::SetBoolean(true),
                            Instruction::MessageFreeShow(id),
                        ],
                        USED,
                    )
                } else {
                    Args::new(context)
                        .string(0, message)
                        .boolean(0, true.into())
                        .call_multiple(
                            [
                                Instruction::MessageFree(id),
                                Instruction::MessageText(id),
                                Instruction::SetBoolean(true),
                                Instruction::CopyBoolean(0, 1),
                                Instruction::SetBoolean(true),
                                Instruction::MessageFreeShow(id),
                            ],
                            USED,
                        )
                }
            }
            Self::FreeMessageUninitialized { id } => {
                (vec![Instruction::MessageFree(id)], MemoryUsed::ZERO)
            }
            Self::MessageDestroy { id } => {
                (vec![Instruction::MessageDestroy(id)], MemoryUsed::ZERO)
            }
            Self::MessageText { id, message } => Args::new(context)
                .string(0, message)
                .call(Instruction::MessageText(id), MemoryUsed::ZERO),
            Self::MessageTimeout { id, timeout } => Args::new(context)
                .float(0, timeout)
                .call(Instruction::MessageTimeout(id), MemoryUsed::ZERO),
            Self::MessageBackground { id, background } => Args::new(context)
                .boolean(0, background)
                .call(Instruction::MessageBackground(id), MemoryUsed::ZERO),
            Self::FreeMessagePosition { id, x, y } => Args::new(context)
                .float(0, x)
                .float(1, y)
                .call(Instruction::MessageFreePosition(id), MemoryUsed::ZERO),
            Self::FreeMessageAlignment { id, alignment } => (
                vec![Instruction::MessageFreeAlignment(id, alignment)],
                MemoryUsed::ZERO,
            ),
            CommandVoid::FreeMessageHorizontalAnchor {
                id,
                horizontal_anchor,
            } => (
                vec![Instruction::MessageFreeHorizontalAnchor(
                    id,
                    horizontal_anchor,
                )],
                MemoryUsed::ZERO,
            ),
            CommandVoid::FreeMessageVerticalAnchor {
                id,
                vertical_anchor,
            } => (
                vec![Instruction::MessageFreeVerticalAnchor(id, vertical_anchor)],
                MemoryUsed::ZERO,
            ),
            CommandVoid::FreeMessageBoxWidth { id, width } => Args::new(context)
                .float(0, width)
                .call(Instruction::MessageFreeBoxWidth(id), MemoryUsed::ZERO),
            CommandVoid::FreeMessageCoordinateSystem {
                id,
                coordinate_system,
            } => (
                vec![Instruction::MessageFreeCoordinateSystem(
                    id,
                    coordinate_system,
                )],
                MemoryUsed::ZERO,
            ),
            CommandVoid::ShowFreeMessage { id, fade, sound } => Args::new(context)
                .boolean(0, fade)
                .boolean(1, sound)
                .call(Instruction::MessageFreeShow(id), MemoryUsed::ZERO),
            CommandVoid::HideFreeMessage { id, fade } => Args::new(context)
                .boolean(0, fade)
                .call(Instruction::MessageFreeHide(id), MemoryUsed::ZERO),
            Self::StoreBoolean {
                uber_identifier,
                value,
                trigger_events,
            } => Args::new(context).boolean(0, value).call(
                Instruction::StoreBoolean(uber_identifier, trigger_events),
                MemoryUsed::ZERO,
            ),
            Self::StoreInteger {
                uber_identifier,
                value,
                trigger_events,
            } => Args::new(context).integer(0, value).call(
                Instruction::StoreInteger(uber_identifier, trigger_events),
                MemoryUsed::ZERO,
            ),
            Self::StoreFloat {
                uber_identifier,
                value,
                trigger_events,
            } => Args::new(context).float(0, value).call(
                Instruction::StoreFloat(uber_identifier, trigger_events),
                MemoryUsed::ZERO,
            ),
            Self::SetBoolean { id, value } => Args::new(context)
                .boolean(0, value)
                .call(Instruction::CopyBoolean(0, id), MemoryUsed::ZERO),
            Self::SetInteger { id, value } => Args::new(context)
                .integer(0, value)
                .call(Instruction::CopyInteger(0, id), MemoryUsed::ZERO),
            Self::SetFloat { id, value } => Args::new(context)
                .float(0, value)
                .call(Instruction::CopyFloat(0, id), MemoryUsed::ZERO),
            Self::SetString { id, value } => Args::new(context)
                .string(0, value)
                .call(Instruction::CopyString(0, id), MemoryUsed::ZERO),
            Self::CircleShape { id, x, y, r } => Args::new(context)
                .float(0, *x)
                .float(1, *y)
                .float(2, *r)
                .call(Instruction::ShapeCircle(id), MemoryUsed::ZERO),
            Self::RectangleShape { id, x1, y1, x2, y2 } => Args::new(context)
                .float(0, *x1)
                .float(1, *y1)
                .float(2, *x2)
                .float(3, *y2)
                .call(Instruction::ShapeRectangle(id), MemoryUsed::ZERO),
            Self::DestroyShape { id } => (vec![Instruction::ShapeDestroy(id)], MemoryUsed::ZERO),
            Self::Save { to_disk } => (
                vec![Instruction::SetBoolean(to_disk), Instruction::Save],
                MemoryUsed::ONE_BOOLEAN,
            ),
            Self::SaveAt { to_disk, x, y } => {
                Args::new(context).float(0, x).float(1, y).call_multiple(
                    [Instruction::SetBoolean(to_disk), Instruction::SaveAt],
                    MemoryUsed::ZERO,
                )
            }
            Self::Warp { x, y } => Args::new(context)
                .float(0, x)
                .float(1, y)
                .call(Instruction::Warp(false), MemoryUsed::ZERO),
            Self::InstantWarp { x, y } => Args::new(context)
                .float(0, x)
                .float(1, y)
                .call(Instruction::Warp(true), MemoryUsed::ZERO),
            Self::Equip { slot, equipment } => {
                (vec![Instruction::Equip(slot, equipment)], MemoryUsed::ZERO)
            }
            Self::Unequip { equipment } => {
                (vec![Instruction::Unequip(equipment)], MemoryUsed::ZERO)
            }
            Self::TriggerGameEvent { game_event } => {
                let index = *context
                    .assembly
                    .event_bindings
                    .game
                    .entry(game_event)
                    .or_insert_with(|| {
                        let index = context.assembly.instructions.len();
                        context.assembly.instructions.push(vec![]);
                        index
                    });

                (vec![Instruction::Execute(index)], MemoryUsed::ZERO)
            }
            Self::TriggerKeybind { bind } => {
                (vec![Instruction::TriggerKeybind(bind)], MemoryUsed::ZERO)
            }
            Self::EnableServerSync { uber_identifier } => (
                vec![Instruction::ServerSyncEnable(uber_identifier)],
                MemoryUsed::ZERO,
            ),
            Self::DisableServerSync { uber_identifier } => (
                vec![Instruction::ServerSyncDisable(uber_identifier)],
                MemoryUsed::ZERO,
            ),
            Self::SpoilerMapIcon {
                id,
                icon,
                x,
                y,
                label,
            } => Args::new(context)
                .float(0, x)
                .float(1, y)
                .string(0, label)
                .call(Instruction::SpoilerMapIcon(id, icon), MemoryUsed::ZERO),
            Self::MarkSpoilerMapIconCollected { id } => Args::new(context).call(
                Instruction::SpoilerMapIconMarkCollected(id),
                MemoryUsed::ZERO,
            ),
            Self::StatsEntry { icon, label } => Args::new(context)
                .string(0, label)
                .call(Instruction::StatsEntry(icon), MemoryUsed::ZERO),
            Self::WarpIcon { id, x, y } => Args::new(context)
                .float(0, x)
                .float(1, y)
                .call(Instruction::WarpIcon(id), MemoryUsed::ZERO),
            Self::SetWarpIconLabel { id, label } => Args::new(context)
                .string(0, label)
                .call(Instruction::WarpIconLabel(id), MemoryUsed::ZERO),
            Self::DestroyWarpIcon { id } => {
                (vec![Instruction::WarpIconDestroy(id)], MemoryUsed::ZERO)
            }
            Self::SetShopItemPrice {
                uber_identifier,
                price,
            } => Args::new(context).integer(0, price).call(
                Instruction::ShopItemPrice(uber_identifier),
                MemoryUsed::ZERO,
            ),
            Self::SetShopItemName {
                uber_identifier,
                name,
            } => Args::new(context)
                .string(0, name)
                .call(Instruction::ShopItemName(uber_identifier), MemoryUsed::ZERO),
            Self::SetShopItemDescription {
                uber_identifier,
                description,
            } => Args::new(context).string(0, description).call(
                Instruction::ShopItemDescription(uber_identifier),
                MemoryUsed::ZERO,
            ),
            Self::SetShopItemIcon {
                uber_identifier,
                icon,
            } => (
                vec![Instruction::ShopItemIcon(uber_identifier, icon)],
                MemoryUsed::ZERO,
            ),
            Self::SetShopItemHidden {
                uber_identifier,
                hidden,
            } => Args::new(context).boolean(0, hidden).call(
                Instruction::ShopItemHidden(uber_identifier),
                MemoryUsed::ZERO,
            ),
            Self::SetShopItemLocked {
                uber_identifier,
                locked,
            } => Args::new(context).boolean(0, locked).call(
                Instruction::ShopItemLocked(uber_identifier),
                MemoryUsed::ZERO,
            ),
            Self::SetWheelItemName {
                wheel,
                position,
                name,
            } => Args::new(context).string(0, name).call(
                Instruction::WheelItemName(wheel, position),
                MemoryUsed::ZERO,
            ),
            Self::SetWheelItemDescription {
                wheel,
                position,
                description,
            } => Args::new(context).string(0, description).call(
                Instruction::WheelItemDescription(wheel, position),
                MemoryUsed::ZERO,
            ),
            Self::SetWheelItemIcon {
                wheel,
                position,
                icon,
            } => (
                vec![Instruction::WheelItemIcon(wheel, position, icon)],
                MemoryUsed::ZERO,
            ),
            Self::SetWheelItemColor {
                wheel,
                position,
                red,
                green,
                blue,
                alpha,
            } => Args::new(context)
                .integer(0, red)
                .integer(1, green)
                .integer(2, blue)
                .integer(3, alpha)
                .call(
                    Instruction::WheelItemColor(wheel, position),
                    MemoryUsed::ZERO,
                ),
            Self::DestroyWheelItem { wheel, position } => (
                vec![Instruction::WheelItemDestroy(wheel, position)],
                MemoryUsed::ZERO,
            ),
            Self::SwitchWheel { wheel } => {
                (vec![Instruction::WheelSwitch(wheel)], MemoryUsed::ZERO)
            }
            Self::SetWheelPinned { wheel, pinned } => Args::new(context)
                .boolean(0, pinned)
                .call(Instruction::WheelPinned(wheel), MemoryUsed::ZERO),
            Self::ResetAllWheels {} => (vec![Instruction::WheelResetAll], MemoryUsed::ZERO),
            Self::SetTrialHint {
                uber_identifier,
                text,
            } => Args::new(context)
                .string(0, text)
                .call(Instruction::TrialHint(uber_identifier), MemoryUsed::ZERO),
            Self::CloseMenu {} => (vec![Instruction::MenuClose], MemoryUsed::ZERO),
            Self::CloseWeaponWheel {} => (vec![Instruction::WeaponWheelClose], MemoryUsed::ZERO),
            Self::DebugLog { message } => Args::new(context)
                .string(0, message)
                .call(Instruction::DebugLog, MemoryUsed::ZERO),
            Self::DealEnemyDamage { amount } => Args::new(context)
                .float(0, amount)
                .call(Instruction::DealEnemyDamage(false), MemoryUsed::ZERO),
            Self::ForceDealEnemyDamage { amount } => Args::new(context)
                .float(0, amount)
                .call(Instruction::DealEnemyDamage(true), MemoryUsed::ZERO),
        }
    }
}

fn multi(
    commands: Vec<CommandVoid>,
    context: &mut CompileContext,
) -> (Vec<Instruction>, MemoryUsed) {
    // these commands don't return values, so we don't have to worry about commands overwriting previous results
    // since multis might be used in arguments, we still have to faithfully return the biggest amount of memory used at any point
    let mut memory_used = MemoryUsed::ZERO;

    let instructions = commands
        .into_iter()
        .flat_map(|command| {
            let (instructions, used) = command.compile(context);
            memory_used.combine(used);
            instructions
        })
        .collect::<Vec<_>>();

    (instructions, memory_used)
}

fn multi_with_return<T: Compile<Output = (Vec<Instruction>, MemoryUsed)>>(
    commands: Vec<CommandVoid>,
    last: T,
    context: &mut CompileContext,
) -> (Vec<Instruction>, MemoryUsed) {
    let (mut instructions, mut memory_used) = multi(commands, context);

    let (last, used) = last.compile(context);
    memory_used.combine(used);
    instructions.extend(last);

    (instructions, memory_used)
}

fn trace_compile_non_constant<T>(t: &T)
where
    T: AsConstant + Display,
{
    if t.as_constant().is_none() {
        trace!("compiling {t}");
    }
}
