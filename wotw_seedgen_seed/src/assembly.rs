use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;
use wotw_seedgen_data::{
    seed_language::output::{
        ArithmeticOperator, Comparator, EqualityComparator, GameEvent, LogicOperator,
    },
    Alignment, CoordinateSystem, EquipSlot, Equipment, HorizontalAnchor, Icon, MapIcon,
    UberIdentifier, VerticalAnchor, WheelItemPosition,
};

/// Contains the compiled seedgen output from snippets and generation that make up the seed.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Assembly {
    /// Bindings of events to indices in `instructions`
    pub event_bindings: EventBindings,
    /// [`Instruction`]s that are referenced from event bindings and other instructions by index
    ///
    /// Each index may store multiple [`Instruction`]s to execute
    pub instructions: Vec<Vec<Instruction>>,
}

/// Bindings of events to instructions
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventBindings {
    /// UberState based event bindings
    ///
    /// The internal order of these must be preserved!
    pub uber_state: Vec<UberStateEventBindings>,
    /// When the [`GameEvent`] triggers, execute the instructions at the index
    pub game: FxHashMap<GameEvent, usize>,
    /// Event bindings for each shape by id
    pub shape: FxHashMap<usize, ShapeEventBindings>,
    /// Event bindings for wheel item by wheel id and position
    pub wheel: FxHashMap<usize, FxHashMap<WheelItemPosition, WheelItemEventBindings>>,
}

/// Based on [`UberStateEvent`], execute the instructions at the index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UberStateEventBindings(pub UberStateEvent, pub usize);

/// Event that triggers based on UberState changes
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UberStateEvent {
    /// Trigger on every change to an UberState
    Change(UberIdentifier),
    /// Index into `instructions`
    ///
    /// After executing the instructions, Boolean Memory 0 determines whether the condition is met.
    /// The last result of executing the instructions should be saved, with the initial value determined on spawn.
    /// The event should only trigger if the last result was `false` and the current result is `true`
    Condition(usize),
}

/// Event bindings for a shape
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShapeEventBindings {
    /// When the shape is entered, execute the instructions at the index
    pub enter: Option<usize>,
    /// When the shape is left, execute the instructions at the index
    pub leave: Option<usize>,
}

/// Event bindings for a wheel item
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WheelItemEventBindings {
    /// When Ability1 is pressed, execute the instructions at the index
    pub ability_1: Option<usize>,
    /// When Ability2 is pressed, execute the instructions at the index
    pub ability_2: Option<usize>,
    /// When Ability3 is pressed, execute the instructions at the index
    pub ability_3: Option<usize>,
}

// TODO breakpoint/debug logging toggle instructions?

/// An instruction, which may be used to affect the world, player or client state
///
/// Mirrors <https://github.com/ori-community/wotw-rando-client/blob/v5/src/Randomizer/seed/instructions>
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Instruction {
    /// Perform `operator` on Float Memory 0 and Float Memory 1 and store the result in Float Memory 0
    ArithmeticFloat(/*operator*/ ArithmeticOperator),
    /// Perform `operator` on Integer Memory 0 and Integer Memory 1 and store the result in Integer Memory 0
    ArithmeticInteger(/*operator*/ ArithmeticOperator),
    /// Convert Boolean Memory 0 to a string and store it in String Memory 0
    BooleanToString,
    /// Perform `operator` on Boolean Memory 0 and Boolean Memory 1 and store the result in Boolean Memory 0
    CompareBoolean(/*operator*/ EqualityComparator),
    /// Perform `operator` on Float Memory 0 and Float Memory 1 and store the result in Boolean Memory 0
    CompareFloat(/*operator*/ Comparator),
    /// Perform `operator` on Integer Memory 0 and Integer Memory 1 and store the result in Boolean Memory 0
    CompareInteger(/*operator*/ Comparator),
    /// Perform `operator` on String Memory 0 and String Memory 1 and store the result in Boolean Memory 0
    CompareString(/*operator*/ EqualityComparator),
    /// Concatenate String Memory 0 and String Memory 1 and store the result in String Memory 0
    Concatenate,
    /// Copy address `from` into address `to` in Boolean Memory
    CopyBoolean(/*from*/ usize, /*to*/ usize),
    /// Copy address `from` into address `to` in Float Memory
    CopyFloat(/*from*/ usize, /*to*/ usize),
    /// Copy address `from` into address `to` in Integer Memory
    CopyInteger(/*from*/ usize, /*to*/ usize),
    /// Copy address `from` into address `to` in String Memory
    CopyString(/*from*/ usize, /*to*/ usize),
    // TODO document
    DealEnemyDamage(/*force*/ bool),
    /// Write String Memory 0 into the client log
    DebugLog,
    /// On every tick where `toggle` is `true` increment `timer` by the delta time in seconds
    DefineTimer(
        /*toggle*/ UberIdentifier,
        /*timer*/ UberIdentifier,
    ),
    /// Equip `equipment` into `slot`
    Equip(/*slot*/ EquipSlot, /*equipment*/ Equipment),
    /// Execute the instructions at `index`
    Execute(/*index*/ usize),
    /// Execute the instructions at `index` if Boolean Memory 0 is `true`
    ExecuteIf(/*index*/ usize),
    /// Copy the value of `uber_identifier` into Boolean Memory 0
    FetchBoolean(/*uber_identifier*/ UberIdentifier),
    /// Copy the value of `uber_identifier` into Float Memory 0
    FetchFloat(/*uber_identifier*/ UberIdentifier),
    /// Copy the value of `uber_identifier` into Integer Memory 0
    FetchInteger(/*uber_identifier*/ UberIdentifier),
    /// Convert Float Memory 0 to an integer and store it in Integer Memory 0
    FloatToInteger,
    /// Convert Float Memory 0 to a string and store it in String Memory 0
    FloatToString,
    /// Convert Integer Memory 0 to a float and store it in Float Memory 0
    IntegerToFloat,
    /// Convert Integer Memory 0 to a string and store it in String Memory 0
    IntegerToString,
    /// Check if Ori is in the circle defined by (Float Memory 0, Float Memory 1) and radius Float Memory 2 and store the result in Boolean Memory 0
    IsInCircle,
    /// Check if Ori is in the hitbox defined by (Float Memory 0, Float Memory 1) and (Float Memory 2, Float Memory 3) and store the result in Boolean Memory 0
    IsInRectangle,
    /// Check if Ori is in a shape
    IsInShape(/*id*/ usize),
    /// Perform `operator` on Boolean Memory 0 and Boolean Memory 1 and store the result in Boolean Memory 0
    LogicOperation(/*operator*/ LogicOperator),
    /// Closes any visible menu screen
    MenuClose,
    /// Update whether the background of message `id` is enabled based on Boolean Memory 0
    MessageBackground(/*id*/ usize),
    /// DESTROY, OBLITERATE and ANNIHILATE message `id`
    MessageDestroy(/*id*/ usize),
    /// Create a free message with `id`
    MessageFree(/*id*/ usize),
    /// Set the `alignment` of free message `id`
    MessageFreeAlignment(/*id*/ usize, /*alignment*/ Alignment),
    /// Sets the box width of free message `id` to Float Memory 0
    MessageFreeBoxWidth(/*id*/ usize),
    /// Sets the coordinate system of free message `id` to `coordinate_system`
    MessageFreeCoordinateSystem(
        /*id*/ usize,
        /*coordinate_system*/ CoordinateSystem,
    ),
    /// Hide free message `id`, using a fade animation if Boolean Memory 0 is `true`
    MessageFreeHide(/*id*/ usize),
    /// Set the `horizontal_anchor` of free message `id`
    MessageFreeHorizontalAnchor(
        /*id*/ usize,
        /*horizontal_anchor*/ HorizontalAnchor,
    ),
    /// Set the position of free message `id` to (Float Memory 0, Float Memory 1)
    MessageFreePosition(/*id*/ usize),
    /// Show free message `id`, using a fade animation if Boolean Memory 0 is `true` and playing a sound if Boolean Memory 1 is `true`
    MessageFreeShow(/*id*/ usize),
    /// Set the `vertical_anchor` of free message `id`
    MessageFreeVerticalAnchor(/*id*/ usize, /*vertical_anchor*/ VerticalAnchor),
    // TODO control whether messages play sound
    /// Create a queued message with String Memory 0 as content and Float Memory 0 as timeout
    MessageQueued(/*index*/ Option<usize>, /*priority*/ bool),
    /// Sets the pickup position for queued messages to (Float Memory 0, Float Memory 1) until the
    /// end of the current instructions scope
    MessageQueuedScopedPickupPosition,
    /// Update the content of message `id` with String Memory 0
    MessageText(/*id*/ usize),
    /// Update the timeout of message `id` with Float Memory 0
    MessageTimeout(/*id*/ usize),
    /// Round Float Memory 0
    Round,
    /// Save the game. Only save to disk if Boolean Memory 0 is `true`.
    Save,
    /// Save the game, but with the position set to (Float Memory 0, Float Memory 1). Only save to disk if Boolean Memory 0 is `true`.
    SaveAt,
    /// Start syncing `uber_identifier` in co-op
    ServerSyncEnable(/*uber_identifier*/ UberIdentifier),
    /// Stop syncing `uber_identifier` in co-op
    ServerSyncDisable(/*uber_identifier*/ UberIdentifier),
    /// Set Boolean Memory 0 to `value`
    SetBoolean(/*value*/ bool),
    /// Set Float Memory 0 to `value`
    SetFloat(/*value*/ f32),
    /// Set Integer Memory 0 to `value`
    SetInteger(/*value*/ i32),
    /// Set String Memory 0 to `value`
    SetString(/*value*/ String),
    /// Create a new circle defined by (Float Memory 0, Float Memory 1) and radius(Float Memory 2
    ShapeCircle(/*id*/ usize),
    /// DESTROY, OBLITERATE and ANNIHILATE shape `id`
    ShapeDestroy(/*id*/ usize),
    /// Create a new rectangle defined by (Float Memory 0, Float Memory 1) and (Float Memory 2, Float Memory 3)
    ShapeRectangle(/*id*/ usize),
    // TODO could instead do a SelectShopItem instruction and then omit the uber_identifier from all the other instructions and similarly for other instructions, might reduce seed size?
    /// Set the description of the shop item at `uber_identifier` to String Memory 0
    ShopItemDescription(/*uber_identifier*/ UberIdentifier),
    /// Set whether the shop item at `uber_identifier` is hidden based on Boolean Memory 0
    ShopItemHidden(/*uber_identifier*/ UberIdentifier),
    /// Set the icon of the shop item at `uber_identifier` to `icon`
    ShopItemIcon(/*uber_identifier*/ UberIdentifier, Icon),
    /// Set whether the shop item at `uber_identifier` is locked based on Boolean Memory 0
    ShopItemLocked(/*uber_identifier*/ UberIdentifier),
    /// Set the display name of the shop item at `uber_identifier` to String Memory 0
    ShopItemName(/*uber_identifier*/ UberIdentifier),
    /// Set the price of the shop item at `uber_identifier` to Integer Memory 0
    ShopItemPrice(/*uber_identifier*/ UberIdentifier),
    /// Create a spoiler map icon with `id` and `icon` at (Float Memory 0, Float Memory 1) with the label set to String Memory 0
    SpoilerMapIcon(/*id*/ usize, /*icon*/ MapIcon),
    /// Marks spoiler map icon with id `id` as collected
    SpoilerMapIconMarkCollected(/*id*/ usize),
    /// Copy the current stack frame's Boolean `index` into Boolean Memory 0
    StackCopyBoolean(/*index*/ usize),
    /// Copy the current stack frame's Float `index` into Float Memory 0
    StackCopyFloat(/*index*/ usize),
    /// Copy the current stack frame's Integer `index` into Integer Memory 0
    StackCopyInteger(/*index*/ usize),
    /// Copy the current stack frame's String `index` into String Memory 0
    StackCopyString(/*index*/ usize),
    /// Pop a stack frame
    StackPop,
    /// Push an empty stack frame
    StackPush,
    /// Copy Boolean Memory 0 into the current stack frame's next boolean
    StackPushBoolean,
    /// Copy Float Memory 0 into the current stack frame's next float
    StackPushFloat,
    /// Copy Integer Memory 0 into the current stack frame's next integer
    StackPushInteger,
    /// Copy String Memory 0 into the current stack frame's next string
    StackPushString,
    /// Create a stats entry with `icon` and the label set to String Memory 0
    StatsEntry(/*icon*/ MapIcon),
    /// Copy the value of Boolean Memory 0 into `uber_identifier`
    StoreBoolean(
        /*uber_identifier*/ UberIdentifier,
        /*trigger_events*/ bool,
    ),
    /// Copy the value of Float Memory 0 into `uber_identifier`
    StoreFloat(
        /*uber_identifier*/ UberIdentifier,
        /*trigger_events*/ bool,
    ),
    /// Copy the value of Integer Memory 0 into `uber_identifier`
    StoreInteger(
        /*uber_identifier*/ UberIdentifier,
        /*trigger_events*/ bool,
    ),
    /// Check whether String Memory 0 contains String Memory 1
    StringContains,
    /// Get the length of String Memory 0 and store it in Integer Memory 0
    StringLength,
    /// Sets the hint text for the trial using `uber_identifier` to String Memory 0
    TrialHint(/*uber_identifier*/ UberIdentifier),
    /// Act as though the user would have pressed `bind`
    TriggerKeybind(/*bind*/ String),
    /// Unequip `equipment` from any slot it may be equipped in
    Unequip(/*equipment*/ Equipment),
    // TODO preload area instruction
    /// Warp the player to (Float Memory 0, Float Memory 1)
    Warp(/*instant*/ bool),
    /// Create a spirit well map icon with `id` that you can warp to at (Float Memory 0, Float Memory 1)
    WarpIcon(/*id*/ usize),
    /// If `id` refers to an existing spirit well icon, DESTROY, OBLITERATE and ANNIHILATE it
    WarpIconDestroy(/*id*/ usize),
    /// If `id` refers to an existing spirit well icon, set its label to String Memory 0
    WarpIconLabel(/*id*/ usize),
    /// Closes the weapon wheel
    WeaponWheelClose,
    /// Set the rgba color of the wheel item in `wheel` at `position` to Integer Memory 0, Integer Memory 1, Integer Memory 2, Integer Memory 3
    WheelItemColor(/*wheel*/ usize, /*position*/ WheelItemPosition),
    /// Set the description of the wheel item in `wheel` at `position` to String Memory 0
    WheelItemDescription(/*wheel*/ usize, /*position*/ WheelItemPosition),
    /// If something exists in `wheel` at `position`, DESTROY, OBLITERATE and ANNIHILATE it
    WheelItemDestroy(/*wheel*/ usize, /*position*/ WheelItemPosition),
    /// Set the icon of the wheel item in `wheel` at `position` to `icon`
    WheelItemIcon(
        /*wheel*/ usize,
        /*position*/ WheelItemPosition,
        /*icon*/ Icon,
    ),
    /// Set the display name of the wheel item in `wheel` at `position` to String Memory 0
    WheelItemName(/*wheel*/ usize, /*position*/ WheelItemPosition),
    /// Sets whether `wheel` is pinned based on Boolean Memory 0
    WheelPinned(/*wheel*/ usize),
    /// Reset all wheel items to their default state
    WheelResetAll,
    /// Switch the active wheel to `wheel`
    WheelSwitch(/*wheel*/ usize),
    /// Store the name of world number `index` in String Memory 0
    WorldName(/*index*/ usize),
}
