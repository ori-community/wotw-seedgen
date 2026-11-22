use super::{
    ArithmeticOperator, Comparator, EqualityComparator, Icon, LogicOperator, Operation,
    StringOrPlaceholder,
};
use crate::{
    seed_language::{ast::ClientEvent, compile, output::operation::Concatenator},
    Alignment, Area, CoordinateSystem, EquipSlot, Equipment, HorizontalAnchor, MapIcon,
    UberIdentifier, VerticalAnchor, WheelBind, WheelItemPosition,
};
use ordered_float::OrderedFloat;
use serde::{Deserialize, Serialize};
use std::mem;
use utoipa::ToSchema;

/// A Command, which may be used to affect the world, player or client state
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Command {
    /// Commands returning [`bool`]
    Boolean(CommandBoolean),
    /// Commands returning [`i32`]
    Integer(CommandInteger),
    /// Commands returning [`f32`]
    Float(CommandFloat),
    /// Commands returning [`StringOrPlaceholder`]
    String(CommandString),
    /// Commands returning [`Area`]
    Area(CommandArea),
    /// Commands returning nothing
    Void(CommandVoid),
}

pub trait AsConstant {
    type Output<'a>
    where
        Self: 'a;

    fn as_constant(&self) -> Option<Self::Output<'_>>;
}

pub trait IntoConstant: Sized {
    type Output;

    fn into_constant(self) -> Result<Self::Output, Self>;
}

// TODO are the typed multis actually used anywhere?

/// Command which returns [`bool`]
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all_fields = "camelCase")]
pub enum CommandBoolean {
    /// Return `value`
    Constant { value: bool },
    /// Return the `index`th boolean function argument
    FunctionArgument { index: usize },
    /// Execute `commands`, then use `last` for the return value
    Multi {
        #[schema(no_recursion)]
        commands: Vec<CommandVoid>,
        #[schema(no_recursion)]
        last: Box<CommandBoolean>,
    },
    /// Return the result of `operation`
    CompareBoolean {
        operation: Box<Operation<CommandBoolean, EqualityComparator>>,
    },
    /// Return the result of `operation`
    CompareInteger {
        operation: Box<Operation<CommandInteger, Comparator>>,
    },
    /// Return the result of `operation`
    CompareFloat {
        operation: Box<Operation<CommandFloat, Comparator>>,
    },
    /// Return the result of `operation`
    CompareString {
        operation: Box<Operation<CommandString, EqualityComparator>>,
    },
    /// Return the result of `operation`
    CompareArea {
        operation: Box<Operation<CommandArea, EqualityComparator>>,
    },
    /// Return the result of `operation`
    LogicOperation {
        operation: Box<Operation<CommandBoolean, LogicOperator>>,
    },
    /// Return the value stored in `uber_identifier`
    // TODO could there be a better naming convention than fetch vs get etc.?
    FetchBoolean { uber_identifier: UberIdentifier },
    /// Get the value stored under `id`
    GetBoolean { id: usize },
    // TODO some kind of lint if things like this appear in trigger conditions
    /// Check if Ori is in box defined by the circle center (x, y) and radius r
    IsInCircle {
        x: Box<CommandFloat>,
        y: Box<CommandFloat>,
        r: Box<CommandFloat>,
    },
    /// Check if Ori is in a position trigger with the given id
    IsInPositionTrigger { id: usize },
    /// Check if Ori is in box defined by the rectangle (x1, y1) and (x2, y2)
    IsInRectangle {
        x1: Box<CommandFloat>,
        y1: Box<CommandFloat>,
        x2: Box<CommandFloat>,
        y2: Box<CommandFloat>,
    },
    StringContains {
        haystack: Box<CommandString>,
        needle: Box<CommandString>,
    },
}

impl CommandBoolean {
    pub fn pickup_condition(uber_identifier: UberIdentifier, value: Option<i32>) -> Self {
        match value {
            None => CommandBoolean::FetchBoolean { uber_identifier },
            Some(value) => CommandBoolean::CompareInteger {
                operation: Box::new(Operation {
                    left: CommandInteger::FetchInteger { uber_identifier },
                    operator: Comparator::GreaterOrEqual,
                    right: value.into(),
                }),
            },
        }
    }
}

impl AsConstant for CommandBoolean {
    type Output<'a> = bool;

    fn as_constant(&self) -> Option<Self::Output<'static>> {
        match self {
            Self::Constant { value } => Some(*value),
            _ => None,
        }
    }
}

impl IntoConstant for CommandBoolean {
    type Output = bool;

    fn into_constant(self) -> Result<Self::Output, Self> {
        match self {
            Self::Constant { value } => Ok(value),
            other => Err(other),
        }
    }
}

impl From<bool> for CommandBoolean {
    fn from(value: bool) -> Self {
        Self::Constant { value }
    }
}

/// Command which returns [`i32`]
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all_fields = "camelCase")]
pub enum CommandInteger {
    /// Return `value`
    Constant { value: i32 },
    /// Return the `index`th boolean function argument
    FunctionArgument { index: usize },
    /// Execute `commands`, then use `last` for the return value
    Multi {
        #[schema(no_recursion)]
        commands: Vec<CommandVoid>,
        #[schema(no_recursion)]
        last: Box<CommandInteger>,
    },
    /// Return the result of `operation`
    Arithmetic {
        operation: Box<Operation<CommandInteger, ArithmeticOperator>>,
    },
    /// Return the value stored in `uber_identifier`
    // TODO these could just be called "Fetch"? This is redundant with the type name
    FetchInteger { uber_identifier: UberIdentifier },
    /// Get the value stored under `id`
    GetInteger { id: usize },
    /// Convert `float` to `f32`
    FromFloat { float: Box<CommandFloat> },
    /// Get the length of `string`
    StringLength { string: Box<CommandString> },
}

impl AsConstant for CommandInteger {
    type Output<'a> = i32;

    fn as_constant(&self) -> Option<Self::Output<'static>> {
        match self {
            Self::Constant { value } => Some(*value),
            _ => None,
        }
    }
}

impl IntoConstant for CommandInteger {
    type Output = i32;

    fn into_constant(self) -> Result<Self::Output, Self> {
        match self {
            Self::Constant { value } => Ok(value),
            other => Err(other),
        }
    }
}

impl From<i32> for CommandInteger {
    fn from(value: i32) -> Self {
        Self::Constant { value }
    }
}

/// Command which returns [`f32`]
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all_fields = "camelCase")]
pub enum CommandFloat {
    /// Return `value`
    Constant {
        #[schema(value_type = f32)]
        value: OrderedFloat<f32>,
    },
    /// Return the `index`th boolean function argument
    FunctionArgument { index: usize },
    /// Execute `commands`, then use `last` for the return value
    Multi {
        #[schema(no_recursion)]
        commands: Vec<CommandVoid>,
        #[schema(no_recursion)]
        last: Box<CommandFloat>,
    },
    /// Return the result of `operation`
    Arithmetic {
        operation: Box<Operation<CommandFloat, ArithmeticOperator>>,
    },
    /// Return the value stored in `uber_identifier`
    FetchFloat { uber_identifier: UberIdentifier },
    /// Get the value stored under `id`
    GetFloat { id: usize },
    /// Convert `integer` to `f32`
    FromInteger {
        #[schema(no_recursion)]
        integer: Box<CommandInteger>,
    },
}

impl AsConstant for CommandFloat {
    type Output<'a> = OrderedFloat<f32>;

    fn as_constant(&self) -> Option<Self::Output<'static>> {
        match self {
            Self::Constant { value } => Some(*value),
            _ => None,
        }
    }
}

impl IntoConstant for CommandFloat {
    type Output = f32;

    fn into_constant(self) -> Result<Self::Output, Self> {
        match self {
            Self::Constant { value } => Ok(*value),
            other => Err(other),
        }
    }
}

impl From<OrderedFloat<f32>> for CommandFloat {
    fn from(value: OrderedFloat<f32>) -> Self {
        Self::Constant { value }
    }
}

impl From<f32> for CommandFloat {
    fn from(value: f32) -> Self {
        OrderedFloat::from(value).into()
    }
}

/// Command which returns [`StringOrPlaceholder`]
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all_fields = "camelCase")]
pub enum CommandString {
    /// Return `value`
    Constant { value: StringOrPlaceholder },
    /// Return the `index`th boolean function argument
    FunctionArgument { index: usize },
    /// Execute `commands`, then use `last` for the return value
    Multi {
        #[schema(no_recursion)]
        commands: Vec<CommandVoid>,
        #[schema(no_recursion)]
        last: Box<CommandString>,
    },
    /// Return a String consisting of `left`, then `right`
    Concatenate {
        operation: Box<Operation<CommandString, Concatenator>>,
    },
    /// Get the value stored under `id`
    GetString { id: usize },
    /// Return the name of world number `index`
    WorldName { index: usize },
    /// Convert `boolean` to `String`
    FromBoolean {
        #[schema(no_recursion)]
        boolean: Box<CommandBoolean>,
    },
    /// Convert `integer` to `String`
    FromInteger {
        #[schema(no_recursion)]
        integer: Box<CommandInteger>,
    },
    /// Convert `float` to `String`
    FromFloat {
        #[schema(no_recursion)]
        float: Box<CommandFloat>,
    },
}

impl AsConstant for CommandString {
    type Output<'a> = &'a String;

    fn as_constant(&self) -> Option<Self::Output<'_>> {
        match self {
            Self::Constant {
                value: StringOrPlaceholder::Value(value),
            } => Some(value),
            _ => None,
        }
    }
}

impl IntoConstant for CommandString {
    type Output = String;

    fn into_constant(self) -> Result<Self::Output, Self> {
        match self {
            Self::Constant {
                value: StringOrPlaceholder::Value(value),
            } => Ok(value),
            other => Err(other),
        }
    }
}

impl AsConstant for StringOrPlaceholder {
    type Output<'a> = &'a String;

    fn as_constant(&self) -> Option<Self::Output<'_>> {
        match self {
            Self::Value(value) => Some(value),
            _ => None,
        }
    }
}

impl IntoConstant for StringOrPlaceholder {
    type Output = String;

    fn into_constant(self) -> Result<Self::Output, Self> {
        match self {
            Self::Value(value) => Ok(value),
            other => Err(other),
        }
    }
}

impl From<StringOrPlaceholder> for CommandString {
    fn from(value: StringOrPlaceholder) -> Self {
        Self::Constant { value }
    }
}

impl From<String> for CommandString {
    fn from(value: String) -> Self {
        StringOrPlaceholder::Value(value).into()
    }
}

impl From<&str> for CommandString {
    fn from(value: &str) -> Self {
        value.to_string().into()
    }
}

/// Command which returns [`Area`]
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all_fields = "camelCase")]
pub enum CommandArea {
    /// Return `value`
    Constant { value: Area },
    /// Execute `commands`, then use `last` for the return value
    Multi {
        #[schema(no_recursion)]
        commands: Vec<CommandVoid>,
        #[schema(no_recursion)]
        last: Box<CommandArea>,
    },
    /// Return the area Ori is currently in
    PlayerArea {},
    /// Return the area currently focused in the map
    MapFocusedArea {},
}

impl AsConstant for CommandArea {
    type Output<'a> = Area;

    fn as_constant(&self) -> Option<Self::Output<'static>> {
        match self {
            Self::Constant { value } => Some(*value),
            _ => None,
        }
    }
}

impl IntoConstant for CommandArea {
    type Output = Area;

    fn into_constant(self) -> Result<Self::Output, Self> {
        match self {
            Self::Constant { value } => Ok(value),
            other => Err(other),
        }
    }
}

impl From<Area> for CommandArea {
    fn from(value: Area) -> Self {
        Self::Constant { value }
    }
}

/// Command which returns nothing
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all_fields = "camelCase")]
pub enum CommandVoid {
    /// Execute `commands`
    Multi {
        #[schema(no_recursion)]
        commands: Vec<CommandVoid>,
    },
    /// Call the function at `index` with the given arguments
    CallFunction {
        booleans: Vec<CommandBoolean>,
        integers: Vec<CommandInteger>,
        floats: Vec<CommandFloat>,
        strings: Vec<CommandString>,
        index: usize,
    },
    /// Only perform `command` if `condition` evaluates to true
    If {
        condition: CommandBoolean,
        #[schema(no_recursion)]
        command: Box<CommandVoid>,
    },
    /// On every tick where `toggle` is `true` increment `timer` by the delta time in seconds
    DefineTimer {
        toggle: UberIdentifier,
        timer: UberIdentifier,
    },
    /// Add `message` to the queue with `timeout` or a default timeout.
    /// If `priority` is true, it should be a priority message.
    /// If `id` is specified, it can later be used to update the message
    QueuedMessage {
        id: Option<usize>,
        priority: bool,
        message: CommandString,
        timeout: Option<CommandFloat>,
    },
    /// Sets the pickup position for queued messages until the end of the
    /// current command scope.
    /// The pickup position is used for animating item messages
    /// from their pickup positions.
    QueuedMessageScopedPickupPosition {
        x: CommandFloat,
        y: CommandFloat,
    },
    // TODO
    // /// Update the `callback` that triggers when queued message `id` is shown
    // QueuedMessageShownCallback { id: usize, callback: usize },
    // /// Update the `callback` that triggers when queued message `id` is hidden
    // QueuedMessageHiddenCallback { id: usize, callback: usize },
    /// Show `message` immediately independent of the queue
    FreeMessage {
        id: usize,
        message: CommandString,
    },
    /// Register a free message with no text or visibility
    FreeMessageUninitialized {
        id: usize,
    },
    /// DESTROY message `id`
    MessageDestroy {
        id: usize,
    },
    /// Update the `message` of message `id`
    MessageText {
        id: usize,
        message: CommandString,
    },
    /// Update the `timeout` of message `id`
    MessageTimeout {
        id: usize,
        timeout: CommandFloat,
    },
    /// Update whether message `id` has a `background`
    MessageBackground {
        id: usize,
        background: CommandBoolean,
    },
    // TODO
    // /// Show free message `id`
    // FreeMessageShow { id: usize },
    // /// Hide free message `id`
    // FreeMessageHide { id: usize },
    // TODO world coordinates
    /// Update the `position` of free message `id`
    FreeMessagePosition {
        id: usize,
        x: CommandFloat,
        y: CommandFloat,
    },
    /// Update the `alignment` of free message `id`
    FreeMessageAlignment {
        id: usize,
        alignment: Alignment,
    },
    /// Set the `horizontal_anchor` of free message `id`
    FreeMessageHorizontalAnchor {
        id: usize,
        horizontal_anchor: HorizontalAnchor,
    },
    /// Set the `vertical_anchor` of free message `id`
    FreeMessageVerticalAnchor {
        id: usize,
        vertical_anchor: VerticalAnchor,
    },
    FreeMessageBoxWidth {
        id: usize,
        width: CommandFloat,
    },
    FreeMessageCoordinateSystem {
        id: usize,
        coordinate_system: CoordinateSystem,
    },
    FreeMessageShow {
        id: usize,
        fade: CommandBoolean,
        sound: CommandBoolean,
    },
    FreeMessageHide {
        id: usize,
        fade: CommandBoolean,
    },
    /// Store `value` in `uber_identifier` and check if any events are triggered
    StoreBoolean {
        uber_identifier: UberIdentifier,
        value: CommandBoolean,
        trigger_events: bool,
    },
    /// Store `value` in `uber_identifier` and check if any events are triggered
    StoreInteger {
        uber_identifier: UberIdentifier,
        value: CommandInteger,
        trigger_events: bool,
    },
    /// Store `value` in `uber_identifier` and check if any events are triggered
    StoreFloat {
        uber_identifier: UberIdentifier,
        value: CommandFloat,
        trigger_events: bool,
    },
    /// Temporarily store `value` under `id`. The value should live at least until the next tick
    SetBoolean {
        id: usize,
        value: CommandBoolean,
    },
    /// Temporarily store `value` under `id`. The value should live at least until the next tick
    SetInteger {
        id: usize,
        value: CommandInteger,
    },
    /// Temporarily store `value` under `id`. The value should live at least until the next tick
    SetFloat {
        id: usize,
        value: CommandFloat,
    },
    /// Temporarily store `value` under `id`. The value should live at least until the next tick
    SetString {
        id: usize,
        value: CommandString,
    },
    /// Create a new circular position defined by center (`x`, `y`) and radius `r`
    PositionTriggerCircle {
        id: usize,
        x: Box<CommandFloat>,
        y: Box<CommandFloat>,
        r: Box<CommandFloat>,
    },
    /// Create a new rectangular position trigger defined by (`x1`, `y1`) and (`x2`, `y2`)
    PositionTriggerRectangle {
        id: usize,
        x1: Box<CommandFloat>,
        y1: Box<CommandFloat>,
        x2: Box<CommandFloat>,
        y2: Box<CommandFloat>,
    },
    /// DESTROY box `id`
    PositionTriggerDestroy {
        id: usize,
    },
    /// Register `action` to trigger when Ori enters box `id`
    PositionTriggerEnterCallback {
        id: usize,
        action: usize,
    },
    /// Register `action` to trigger when Ori leaves box `id`
    PositionTriggerLeaveCallback {
        id: usize,
        action: usize,
    },
    /// Save the game
    Save {
        to_disk: bool,
    },
    /// Save the game at `position`
    SaveAt {
        to_disk: bool,
        x: CommandFloat,
        y: CommandFloat,
    },
    /// Warp the player to (`x`, `y`)
    Warp {
        x: CommandFloat,
        y: CommandFloat,
    },
    /// Instantly Warp the player to (`x`, `y`)
    InstantWarp {
        x: CommandFloat,
        y: CommandFloat,
    },
    /// Equip `equipment` into `slot`
    Equip {
        slot: EquipSlot,
        equipment: Equipment,
    },
    /// Unequip `equipment` from any slot it may be equipped in
    Unequip {
        equipment: Equipment,
    },
    /// Act as though the client would have sent `client_event`
    TriggerClientEvent {
        client_event: ClientEvent,
    },
    /// Act as though the user would have pressed `bind`
    // TODO add possible binds to data crate and then simulate
    TriggerKeybind {
        bind: String,
    },
    /// Start syncing `uber_identifier` in co-op
    EnableServerSync {
        uber_identifier: UberIdentifier,
    },
    /// Stop syncing `uber_identifier` in co-op
    DisableServerSync {
        uber_identifier: UberIdentifier,
    },
    /// Create a spoiler map icon with `id` and `icon` at (`x`, `y`) with the label set to `label`
    CreateSpoilerMapIcon {
        id: usize,
        icon: MapIcon,
        x: CommandFloat,
        y: CommandFloat,
        label: CommandString,
    },
    /// Marks spoiler map icon with id `id` as collected
    MarkSpoilerMapIconCollected {
        id: usize,
    },
    /// Create a stats entry with `icon` with the label set to `label`
    CreateStatsEntry {
        icon: MapIcon,
        label: CommandString,
    },
    /// Create a spirit well icon that you can warp to on the map at (`x`, `y`)
    CreateWarpIcon {
        id: usize,
        x: CommandFloat,
        y: CommandFloat,
    },
    /// Set the map label of an existing spirit well icon `id` to `label`
    SetWarpIconLabel {
        id: usize,
        label: CommandString,
    },
    /// DESTROY the spirit well icon `id`
    DestroyWarpIcon {
        id: usize,
    },
    // TODO would seem more efficient to set these at once to save uber_identifier lookups
    // (same for wheel stuff)
    /// Set the price of the shop item at `uber_identifier` to `price`
    SetShopItemPrice {
        uber_identifier: UberIdentifier,
        price: CommandInteger,
    },
    /// Set the display name of the shop item at `uber_identifier` to `name`
    SetShopItemName {
        uber_identifier: UberIdentifier,
        name: CommandString,
    },
    /// Set the description of the shop item at `uber_identifier` to `description`
    SetShopItemDescription {
        uber_identifier: UberIdentifier,
        description: CommandString,
    },
    /// Set the icon of the shop item at `uber_identifier` to `icon`
    SetShopItemIcon {
        uber_identifier: UberIdentifier,
        icon: Icon,
    },
    /// Set the shop item at `uber_identifier` to be `hidden`
    SetShopItemHidden {
        uber_identifier: UberIdentifier,
        hidden: CommandBoolean,
    },
    /// Set the shop item at `uber_identifier` to be `locked`
    SetShopItemLocked {
        uber_identifier: UberIdentifier,
        locked: CommandBoolean,
    },
    /// Set the display name of the wheel item in `wheel` at `position` to `name`
    SetWheelItemName {
        wheel: usize,
        position: WheelItemPosition,
        name: CommandString,
    },
    /// Set the description of the wheel item in `wheel` at `position` to `description`
    SetWheelItemDescription {
        wheel: usize,
        position: WheelItemPosition,
        description: CommandString,
    },
    /// Set the icon of the wheel item in `wheel` at `position` to `icon`
    SetWheelItemIcon {
        wheel: usize,
        position: WheelItemPosition,
        icon: Icon,
    },
    /// Set the rgba color of the wheel item in `wheel` at `position` to `red`, `green`, `blue`, `alpha`
    SetWheelItemColor {
        wheel: usize,
        position: WheelItemPosition,
        red: CommandInteger,
        green: CommandInteger,
        blue: CommandInteger,
        alpha: CommandInteger,
    },
    /// When pressing `bind` with the wheel item in `wheel` at `position` selected, lookup and perform `action`
    SetWheelItemAction {
        wheel: usize,
        position: WheelItemPosition,
        bind: WheelBind,
        action: usize,
    },
    /// Remove the wheel item in `wheel` at `position`
    DestroyWheelItem {
        wheel: usize,
        position: WheelItemPosition,
    },
    /// Switch the active wheel to `wheel`
    SwitchWheel {
        wheel: usize,
    },
    /// If a `wheel` is `pinned`, it should remain the active wheel after closing and reopening the randomizer wheel
    SetWheelPinned {
        wheel: usize,
        pinned: CommandBoolean,
    },
    /// Reset all wheel items to their default state
    ResetAllWheels {},
    /// Sets the hint text for the trial using `uber_identifier` to `text`
    SetTrialHint {
        uber_identifier: UberIdentifier,
        text: CommandString,
    },
    /// Closes any open menu screen
    CloseMenu {},
    /// Closes the weapon wheel
    CloseWeaponWheel {},
    /// Write `message` into the client log
    DebugLog {
        message: CommandString,
    },
    DealEnemyDamage {
        amount: CommandFloat,
    },
    ForceDealEnemyDamage {
        amount: CommandFloat,
    },
}

impl CommandVoid {
    // TODO are these useful in more places?
    pub fn prepend(&mut self, other: CommandVoid) {
        match (self, other) {
            (CommandVoid::Multi { commands }, CommandVoid::Multi { commands: mut more }) => {
                more.append(commands);

                *commands = more;
            }
            (CommandVoid::Multi { commands }, single_other) => commands.insert(0, single_other),
            (single, CommandVoid::Multi { mut commands }) => {
                let last = mem::replace(single, compile::empty());

                commands.push(last);

                *single = CommandVoid::Multi { commands };
            }
            (single, single_other) => {
                let last = mem::replace(single, compile::empty());

                let commands = vec![single_other, last];

                *single = CommandVoid::Multi { commands };
            }
        }
    }

    pub fn append(&mut self, other: CommandVoid) {
        match (self, other) {
            (CommandVoid::Multi { commands }, CommandVoid::Multi { commands: mut more }) => {
                commands.append(&mut more);
            }
            (CommandVoid::Multi { commands }, single_other) => commands.push(single_other),
            (single, CommandVoid::Multi { mut commands }) => {
                let head = mem::replace(single, compile::empty());

                commands.insert(0, head);

                *single = CommandVoid::Multi { commands };
            }
            (single, single_other) => {
                let head = mem::replace(single, compile::empty());

                let commands = vec![head, single_other];

                *single = CommandVoid::Multi { commands };
            }
        }
    }
}
