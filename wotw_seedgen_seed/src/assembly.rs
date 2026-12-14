use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;
use wotw_seedgen_data::{
    seed_language::output::{
        ArithmeticOperator, ClientTrigger, Comparator, EqualityComparator, LogicOperator,
    },
    Alignment, CoordinateSystem, EquipSlot, Equipment, HorizontalAnchor, Icon, MapIcon,
    UberIdentifier, VerticalAnchor, WheelItemPosition,
};

/// Contains the compiled seedgen output from snippets and generation that make up the seed.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Assembly {
    /// Mappings of triggers to indices in `command_lookup`
    pub triggers: Triggers,
    /// [`Command`]s that are referenced from triggers and other commands by index
    ///
    /// Each index may store multiple [`Command`]s to execute
    pub command_lookup: Vec<Vec<Command>>,
}

/// Map of the various trigger kinds
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Triggers {
    /// Specific client triggers that execute the command at the index
    pub client: FxHashMap<ClientTrigger, usize>,
    /// Commands for each shape by id
    pub shape: FxHashMap<usize, ShapeCommands>,
    /// Commands for wheel item by wheel id and position
    pub wheel: FxHashMap<usize, FxHashMap<WheelItemPosition, WheelItemCommands>>,
    /// UberState based triggers
    ///
    /// The internal order of these must be preserved!
    pub uber_state: Vec<UberStateTriggerMapping>,
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShapeCommands {
    /// When the shape is entered, execute the command at the index
    pub enter: Option<usize>,
    /// When the shape is left, execute the command at the index
    pub leave: Option<usize>,
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WheelItemCommands {
    pub ability_1: Option<usize>,
    pub ability_2: Option<usize>,
    pub ability_3: Option<usize>,
}

/// Whenever UberState changes should trigger according to the [`UberStateTrigger`],
/// execute the command at the index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UberStateTriggerMapping(pub UberStateTrigger, pub usize);

/// Trigger based on UberState changes
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UberStateTrigger {
    /// Trigger on every change to an UberIdentifier
    Binding(UberIdentifier),
    /// Index into `command_lookup`
    ///
    /// After executing the command, Boolean Memory 0 determines whether the condition is met.
    /// The last result of executing the command should be saved, with an initial value of `false`.
    /// The trigger should only fire if the last result was `false` and the current result is `true`
    Condition(usize),
}

// TODO breakpoint/debug logging toggle command?

/// A Command, which may be used to affect the world, player or client state
///
/// Mirrors <https://github.com/ori-community/wotw-rando-client/blob/v5/src/Randomizer/seed/instructions>
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Command {
    /// Push an empty stack frame
    StackPush,
    /// Copy Boolean Memory 0 into the current stack frame's next boolean
    StackPushBoolean,
    /// Copy Integer Memory 0 into the current stack frame's next integer
    StackPushInteger,
    /// Copy Float Memory 0 into the current stack frame's next float
    StackPushFloat,
    /// Copy String Memory 0 into the current stack frame's next string
    StackPushString,
    /// Copy the current stack frame's Boolean `index` into Boolean Memory 0
    StackCopyBoolean(/*index*/ usize),
    /// Copy the current stack frame's Integer `index` into Integer Memory 0
    StackCopyInteger(/*index*/ usize),
    /// Copy the current stack frame's Float `index` into Float Memory 0
    StackCopyFloat(/*index*/ usize),
    /// Copy the current stack frame's String `index` into String Memory 0
    StackCopyString(/*index*/ usize),
    /// Pop a stack frame
    StackPop,
    /// Execute the commands at `index` in command_lookup
    Execute(/*index*/ usize),
    /// Execute the commands at `index` in command_lookup if Boolean Memory 0 is `true`
    ExecuteIf(/*index*/ usize),
    /// Set Boolean Memory 0 to `value`
    SetBoolean(/*value*/ bool),
    /// Set Integer Memory 0 to `value`
    SetInteger(/*value*/ i32),
    /// Set Float Memory 0 to `value`
    SetFloat(/*value*/ f32),
    /// Set String Memory 0 to `value`
    SetString(/*value*/ String),
    /// Copy address `from` into address `to` in Boolean Memory
    CopyBoolean(/*from*/ usize, /*to*/ usize),
    /// Copy address `from` into address `to` in Integer Memory
    CopyInteger(/*from*/ usize, /*to*/ usize),
    /// Copy address `from` into address `to` in Float Memory
    CopyFloat(/*from*/ usize, /*to*/ usize),
    /// Copy address `from` into address `to` in String Memory
    CopyString(/*from*/ usize, /*to*/ usize),
    /// Copy the value of `uber_identifier` into Boolean Memory 0
    FetchBoolean(/*uber_identifier*/ UberIdentifier),
    /// Copy the value of `uber_identifier` into Integer Memory 0
    FetchInteger(/*uber_identifier*/ UberIdentifier),
    /// Copy the value of `uber_identifier` into Float Memory 0
    FetchFloat(/*uber_identifier*/ UberIdentifier),
    /// Copy the value of Boolean Memory 0 into `uber_identifier`
    StoreBoolean(
        /*uber_identifier*/ UberIdentifier,
        /*fire_triggers*/ bool,
    ),
    /// Copy the value of Integer Memory 0 into `uber_identifier`
    StoreInteger(
        /*uber_identifier*/ UberIdentifier,
        /*fire_triggers*/ bool,
    ),
    /// Copy the value of Float Memory 0 into `uber_identifier`
    StoreFloat(
        /*uber_identifier*/ UberIdentifier,
        /*fire_triggers*/ bool,
    ),
    /// Perform `operator` on Boolean Memory 0 and Boolean Memory 1 and store the result in Boolean Memory 0
    CompareBoolean(/*operator*/ EqualityComparator),
    /// Perform `operator` on Integer Memory 0 and Integer Memory 1 and store the result in Boolean Memory 0
    CompareInteger(/*operator*/ Comparator),
    /// Perform `operator` on Float Memory 0 and Float Memory 1 and store the result in Boolean Memory 0
    CompareFloat(/*operator*/ Comparator),
    /// Perform `operator` on String Memory 0 and String Memory 1 and store the result in Boolean Memory 0
    CompareString(/*operator*/ EqualityComparator),
    /// Perform `operator` on Boolean Memory 0 and Boolean Memory 1 and store the result in Boolean Memory 0
    LogicOperation(/*operator*/ LogicOperator),
    /// Perform `operator` on Integer Memory 0 and Integer Memory 1 and store the result in Integer Memory 0
    ArithmeticInteger(/*operator*/ ArithmeticOperator),
    /// Perform `operator` on Float Memory 0 and Float Memory 1 and store the result in Float Memory 0
    ArithmeticFloat(/*operator*/ ArithmeticOperator),
    /// Round Float Memory 0
    Round,
    /// Concatenate String Memory 0 and String Memory 1 and store the result in String Memory 0
    Concatenate,
    /// Convert Float Memory 0 to an integer and store it in Integer Memory 0
    FloatToInteger,
    /// Convert Integer Memory 0 to a float and store it in Float Memory 0
    IntegerToFloat,
    /// Convert Boolean Memory 0 to a string and store it in String Memory 0
    BooleanToString,
    /// Convert Integer Memory 0 to a string and store it in String Memory 0
    IntegerToString,
    /// Convert Float Memory 0 to a string and store it in String Memory 0
    FloatToString,
    /// Get the length of String Memory 0 and store it in Integer Memory 0
    StringLength,
    /// Check whether String Memory 0 contains String Memory 1
    StringContains,
    /// On every tick where `toggle` is `true` increment `timer` by the delta time in seconds
    DefineTimer(
        /*toggle*/ UberIdentifier,
        /*timer*/ UberIdentifier,
    ),
    /// Store the name of world number `index` in String Memory 0
    WorldName(/*index*/ usize),
    // TODO control whether messages play sound
    /// Create a queued message with String Memory 0 as content and Float Memory 0 as timeout
    QueuedMessage(/*index*/ Option<usize>, /*priority*/ bool),
    /// Sets the pickup position for queued messages to (Float Memory 0, Float Memory 1) until the
    /// end of the current command scope
    QueuedMessageScopedPickupPosition,
    /// Create a free message with `id`
    FreeMessage(/*id*/ usize),
    /// DESTROY, OBLITERATE and ANNIHILATE message `id`
    MessageDestroy(/*id*/ usize),
    /// Update the content of message `id` with String Memory 0
    MessageText(/*id*/ usize),
    /// Update the timeout of message `id` with Float Memory 0
    MessageTimeout(/*id*/ usize),
    /// Update whether the background of message `id` is enabled based on Boolean Memory 0
    MessageBackground(/*id*/ usize),
    /// Show free message `id`, using a fade animation if Boolean Memory 0 is `true` and playing a sound if Boolean Memory 1 is `true`
    FreeMessageShow(/*id*/ usize),
    /// Hide free message `id`, using a fade animation if Boolean Memory 0 is `true`
    FreeMessageHide(/*id*/ usize),
    /// Set the position of free message `id` to (Float Memory 0, Float Memory 1)
    FreeMessagePosition(/*id*/ usize),
    /// Set the `alignment` of free message `id`
    FreeMessageAlignment(/*id*/ usize, /*alignment*/ Alignment),
    /// Set the `horizontal_anchor` of free message `id`
    FreeMessageHorizontalAnchor(
        /*id*/ usize,
        /*horizontal_anchor*/ HorizontalAnchor,
    ),
    /// Set the `vertical_anchor` of free message `id`
    FreeMessageVerticalAnchor(/*id*/ usize, /*vertical_anchor*/ VerticalAnchor),
    /// Sets the box width of free message `id` to Float Memory 0
    FreeMessageBoxWidth(/*id*/ usize),
    /// Sets the coordinate system of free message `id` to `coordinate_system`
    FreeMessageCoordinateSystem(
        /*id*/ usize,
        /*coordinate_system*/ CoordinateSystem,
    ),
    // TODO missing SetSideMapMessage
    /// Create a new circle defined by (Float Memory 0, Float Memory 1) and radius(Float Memory 2
    ShapeCircle(/*id*/ usize),
    /// Create a new rectangle defined by (Float Memory 0, Float Memory 1) and (Float Memory 2, Float Memory 3)
    ShapeRectangle(/*id*/ usize),
    /// DESTROY, OBLITERATE and ANNIHILATE shape `id`
    ShapeDestroy(/*id*/ usize),
    /// Check if Ori is in the circle defined by (Float Memory 0, Float Memory 1) and radius Float Memory 2 and store the result in Boolean Memory 0
    IsInCircle,
    /// Check if Ori is in a shape
    IsInShape(/*id*/ usize),
    /// Check if Ori is in the hitbox defined by (Float Memory 0, Float Memory 1) and (Float Memory 2, Float Memory 3) and store the result in Boolean Memory 0
    IsInRectangle,
    /// Save the game. Only save to disk if Boolean Memory 0 is `true`.
    Save,
    /// Save the game, but with the position set to (Float Memory 0, Float Memory 1). Only save to disk if Boolean Memory 0 is `true`.
    SaveAt,
    // TODO preload area command
    /// Warp the player to (Float Memory 0, Float Memory 1)
    Warp(/*instant*/ bool),
    /// Equip `equipment` into `slot`
    Equip(/*slot*/ EquipSlot, /*equipment*/ Equipment),
    /// Unequip `equipment` from any slot it may be equipped in
    Unequip(/*equipment*/ Equipment),
    /// Act as though the user would have pressed `bind`
    TriggerKeybind(/*bind*/ String),
    /// Start syncing `uber_identifier` in co-op
    EnableServerSync(/*uber_identifier*/ UberIdentifier),
    /// Stop syncing `uber_identifier` in co-op
    DisableServerSync(/*uber_identifier*/ UberIdentifier),
    /// Create a spoiler map icon with `id` and `icon` at (Float Memory 0, Float Memory 1) with the label set to String Memory 0
    CreateSpoilerMapIcon(/*id*/ usize, /*icon*/ MapIcon),
    /// Marks spoiler map icon with id `id` as collected
    MarkSpoilerMapIconCollected(/*id*/ usize),
    /// Create a stats entry with `icon` and the label set to String Memory 0
    CreateStatsEntry(/*icon*/ MapIcon),
    /// Create a spirit well map icon with `id` that you can warp to at (Float Memory 0, Float Memory 1)
    CreateWarpIcon(/*id*/ usize),
    /// If `id` refers to an existing spirit well icon, set its label to String Memory 0
    SetWarpIconLabel(/*id*/ usize),
    /// If `id` refers to an existing spirit well icon, DESTROY, OBLITERATE and ANNIHILATE it
    DestroyWarpIcon(/*id*/ usize),
    // TODO could instead do a SelectShopItem command and then omit the uber_identifier from all the other commands and similarly for other commands, might reduce seed size?
    /// Set the price of the shop item at `uber_identifier` to Integer Memory 0
    SetShopItemPrice(/*uber_identifier*/ UberIdentifier),
    /// Set the display name of the shop item at `uber_identifier` to String Memory 0
    SetShopItemName(/*uber_identifier*/ UberIdentifier),
    /// Set the description of the shop item at `uber_identifier` to String Memory 0
    SetShopItemDescription(/*uber_identifier*/ UberIdentifier),
    /// Set the icon of the shop item at `uber_identifier` to `icon`
    SetShopItemIcon(/*uber_identifier*/ UberIdentifier, Icon),
    /// Set whether the shop item at `uber_identifier` is hidden based on Boolean Memory 0
    SetShopItemHidden(/*uber_identifier*/ UberIdentifier),
    /// Set whether the shop item at `uber_identifier` is locked based on Boolean Memory 0
    SetShopItemLocked(/*uber_identifier*/ UberIdentifier),
    /// Set the display name of the wheel item in `wheel` at `position` to String Memory 0
    SetWheelItemName(/*wheel*/ usize, /*position*/ WheelItemPosition),
    /// Set the description of the wheel item in `wheel` at `position` to String Memory 0
    SetWheelItemDescription(/*wheel*/ usize, /*position*/ WheelItemPosition),
    /// Set the icon of the wheel item in `wheel` at `position` to `icon`
    SetWheelItemIcon(
        /*wheel*/ usize,
        /*position*/ WheelItemPosition,
        /*icon*/ Icon,
    ),
    /// Set the rgba color of the wheel item in `wheel` at `position` to Integer Memory 0, Integer Memory 1, Integer Memory 2, Integer Memory 3
    SetWheelItemColor(/*wheel*/ usize, /*position*/ WheelItemPosition),
    /// If something exists in `wheel` at `position`, DESTROY, OBLITERATE and ANNIHILATE it
    DestroyWheelItem(/*wheel*/ usize, /*position*/ WheelItemPosition),
    /// Switch the active wheel to `wheel`
    SwitchWheel(/*wheel*/ usize),
    /// Sets whether `wheel` is pinned based on Boolean Memory 0
    SetWheelPinned(/*wheel*/ usize),
    /// Reset all wheel items to their default state
    ResetAllWheels,
    /// Sets the hint text for the trial using `uber_identifier` to String Memory 0
    SetTrialHint(/*uber_identifier*/ UberIdentifier),
    /// Closes any visible menu screen
    CloseMenu,
    /// Closes the weapon wheel
    CloseWeaponWheel,
    /// Write String Memory 0 into the client log
    DebugLog,
    DealEnemyDamage(/*force*/ bool),
    // TODO missing SetDebuggerTrace
    // TODO missing SetTextWithId (?)
}
