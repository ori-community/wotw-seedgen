// TODO investigate optimizing type sizes

mod traverse;

pub use traverse::{
    get_command_arg, get_command_arg_ref, get_command_args_ref, inspect_command_arg,
    inspect_command_args, Handler, Traverse,
};

use std::{fmt::Display, str::FromStr};

use crate::{
    seed_language::{
        token::{Token, Tokenizer, TOKENIZER},
        types::Type,
    },
    Alignment, Area, CoordinateSystem, Corner, EquipSlot, Equipment, GromIcon, HorizontalAnchor,
    LupoIcon, MapIcon, OpherIcon, Shard, Skill, Teleporter, TuleyIcon, VerticalAnchor,
    WeaponUpgrade, WheelItemPosition,
};
use ordered_float::OrderedFloat;
use serde::{Deserialize, Serialize};
use serde_repr::{Deserialize_repr, Serialize_repr};
use strum::{Display, EnumDiscriminants, VariantNames};
use utoipa::ToSchema;
use wotw_seedgen_derive::VariantArray;
use wotw_seedgen_parse::{parse_ast, Error, ErrorKind, ErrorMode, ParseResult};

use crate::icon::GenericIcon;
pub use wotw_seedgen_parse::{
    Ast, Identifier, NoTrailingInput, Once, Parser, Recover, Recoverable, Result, Separated,
    SeparatedNonEmpty, Span, Spanned, SpannedOption, Symbol,
};

pub type Delimited<const OPEN: char, Content, const CLOSE: char> =
    wotw_seedgen_parse::Delimited<Spanned<Symbol<OPEN>>, Content, Spanned<Symbol<CLOSE>>>;
pub type Punctuated<Item, const PUNCTUATION: char> =
    wotw_seedgen_parse::Punctuated<Item, Symbol<PUNCTUATION>>;

#[inline]
pub fn parse_seed_ast<'source, V>(source: &'source str) -> ParseResult<V>
where
    V: Ast<'source, Tokenizer>,
{
    parse_ast(source, TOKENIZER)
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Ast)]
pub struct Snippet<'source> {
    pub contents: Vec<Recoverable<Content<'source>, RecoverContent>>,
}

impl<'source> Snippet<'source> {
    #[inline]
    pub fn parse(source: &'source str) -> ParseResult<Self> {
        parse_seed_ast(source)
    }
}

pub struct RecoverContent;
impl<'source> Recover<'source, Tokenizer> for RecoverContent {
    fn recover(parser: &mut Parser<'source, Tokenizer>) {
        // TODO this can skip delimiters
        while !(parser.is_finished() || matches!(parser.current_slice(), "#" | "!" | "on" | "fun"))
        {
            parser.step();
        }
    }
}

pub struct RecoverPass;
impl<'source> Recover<'source, Tokenizer> for RecoverPass {
    fn recover(_parser: &mut Parser<'source, Tokenizer>) {}
}

pub struct RecoverSkipExpression;
impl<'source> Recover<'source, Tokenizer> for RecoverSkipExpression {
    fn recover(parser: &mut Parser<'source, Tokenizer>) {
        Expression::ast_no_errors(parser);
    }
}

pub struct RecoverCommandArg;
impl<'source> Recover<'source, Tokenizer> for RecoverCommandArg {
    fn recover(parser: &mut Parser<'source, Tokenizer>) {
        while !(parser.is_finished() || matches!(parser.current_slice(), "," | ")")) {
            parser.step();
        }
    }
}

// note: has hardcoded completions in lsp
#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub enum Content<'source> {
    Event(Spanned<On>, Recoverable<Event<'source>, RecoverContent>),
    Function(
        Spanned<Fun>,
        Recoverable<FunctionDefinition<'source>, RecoverContent>,
    ),
    Command(
        Spanned<Symbol<'!'>>,
        Recoverable<Command<'source>, RecoverContent>,
    ),
    Annotation(
        Spanned<Symbol<'#'>>,
        Recoverable<Annotation<'source>, RecoverContent>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(token = Token::On)]
pub struct On;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct Event<'source> {
    pub trigger: Trigger<'source>,
    pub action: Recoverable<Action<'source>, RecoverContent>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub enum Trigger<'source> {
    Client(Spanned<ClientTrigger>),
    Shape(
        Spanned<ShapeTriggerKind>,
        Recoverable<ShapeTrigger<'source>, RecoverContent>,
    ),
    Wheel(
        Spanned<WheelTriggerKind>,
        Recoverable<WheelTrigger<'source>, RecoverContent>,
    ),
    UberState(UberStateTrigger<'source>),
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub enum ShapeTriggerKind {
    EnterShape,
    LeaveShape,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ShapeTrigger<'source> {
    pub id: Spanned<&'source str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub enum WheelTriggerKind {
    Wheel,
    WheelAbility1,
    WheelAbility2,
    WheelAbility3,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct WheelTrigger<'source> {
    pub id: Spanned<&'source str>,
    pub position: Expression<'source>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub enum UberStateTrigger<'source> {
    Binding(
        Spanned<Change>,
        Recoverable<TriggerBinding<'source>, RecoverSkipExpression>,
    ),
    Condition(Expression<'source>),
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Ast,
    Display,
    Serialize,
    Deserialize,
    ToSchema,
    VariantArray,
)]
#[ast(case = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum ClientTrigger {
    /// Trigger when starting a new file
    Spawn,
    /// Whenever respawning after death. Specifically does not include voiding out.
    RespawnAfterDeath,
    /// Whenever the game loads a save state. This happens for example after dying, when loading a
    /// save from the main menu or when voiding out.
    SaveLoaded,
    /// Whenever the seed changed in an active save file.
    SeedChanged,
    /// Helper for initializing static (i.e. non-serialized) data that triggers on [`ClientTrigger::Spawn`],
    /// [`ClientTrigger::SaveLoaded`] and [`ClientTrigger::SeedChanged`].
    /// TODO: This probably shouldn't exist in the end because there probably shouldn't be
    ///       non-serialized data that is kept around.
    Initialize,
    // TODO on input <bind>? Or add all bindings to the `input` uberState group so you can trigger on press/release or check their current state?
    /// Trigger on keybind
    Binding1,
    /// Trigger on keybind
    Binding2,
    /// Trigger on keybind
    Binding3,
    /// Trigger on keybind
    Binding4,
    /// Trigger on keybind
    Binding5,
    /// Trigger on the Show Progress keybind
    ProgressMessage,
    /// Trigger every frame
    Tick,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub enum TriggerBinding<'source> {
    UberIdentifier(UberIdentifier<'source>),
    Identifier(Spanned<Identifier<'source>>),
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(token = Token::Change)]
pub struct Change;

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(token = Token::Fun)]
pub struct Fun;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct FunctionDefinition<'source> {
    pub identifier: Spanned<Identifier<'source>>,
    pub signature: FunctionSignature<'source>,
    pub actions: Delimited<'{', Vec<Action<'source>>, '}'>,
}

pub type FunctionSignature<'source> = Delimited<'(', Punctuated<FunctionArg<'source>, ','>, ')'>;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct FunctionArg<'source> {
    pub identifier: Spanned<Identifier<'source>>,
    pub colon: Symbol<':'>,
    pub ty: Spanned<Type>,
}

// TODO I think I want a let-style syntax that compiles into all the set and get functions and then remove those to solve the confusion around store vs. set
#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub enum Action<'source> {
    Condition(Spanned<If>, Box<ActionCondition<'source>>),
    Function(Box<FunctionCall<'source>>),
    Multi(Delimited<'{', Vec<Action<'source>>, '}'>),
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(token = Token::If)]
pub struct If;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ActionCondition<'source> {
    pub condition: Expression<'source>,
    pub action: Recoverable<Action<'source>, RecoverContent>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct FunctionCall<'source> {
    pub identifier: Spanned<Identifier<'source>>,
    pub parameters: Delimited<'(', Punctuated<Expression<'source>, ','>, ')'>,
}

#[derive(Debug, Clone, PartialEq, Eq, Span)]
pub enum Expression<'source> {
    Value(ExpressionValue<'source>),
    Operation(Box<Operation<'source>>),
}

#[derive(Debug, Clone, PartialEq, Eq, Span)]
pub struct Operation<'source> {
    pub left: Expression<'source>,
    pub operator: Spanned<Operator>,
    pub right: Expression<'source>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub enum ExpressionValue<'source> {
    Group(Delimited<'(', Once<Box<Expression<'source>>>, ')'>),
    Action(Action<'source>),
    Literal(Spanned<Literal<'source>>),
    Identifier(Spanned<Identifier<'source>>),
}

// Manual implementation to support operator precedence
impl<'source> Ast<'source, Tokenizer> for Expression<'source> {
    fn ast_impl<E: ErrorMode>(parser: &mut Parser<'source, Tokenizer>) -> Option<Self> {
        fn precedence(operator: Operator) -> u8 {
            match operator {
                Operator::Arithmetic(ArithmeticOperator::Multiply | ArithmeticOperator::Divide) => {
                    3
                }
                Operator::Arithmetic(ArithmeticOperator::Add | ArithmeticOperator::Subtract) => 2,
                Operator::Comparator(_) => 1,
                Operator::Logic(_) => 0,
            }
        }

        fn resolve_precedence(
            mut sequence: SeparatedNonEmpty<ExpressionValue, Spanned<Operator>>,
        ) -> Expression {
            let current_operator_index = sequence
                .more
                .iter()
                .enumerate()
                // TODO this is important for correct a - b - c precedence, but it increases the memory slots required, maybe investigate why
                .rev()
                .min_by_key(|(_, (operator, _))| precedence(operator.data))
                .map(|(index, _)| index);

            match current_operator_index {
                None => Expression::Value(sequence.first),
                Some(index) => {
                    // We know index < len and split_off does not panic if index == len
                    let right = sequence.more.split_off(index + 1);
                    // We know len > 0 because we split off at index + 1
                    let (operator, first_right) = sequence.more.pop().unwrap();
                    let right_sequence = SeparatedNonEmpty {
                        first: first_right,
                        more: right,
                    };

                    Expression::Operation(Box::new(Operation {
                        left: resolve_precedence(sequence),
                        operator,
                        right: resolve_precedence(right_sequence),
                    }))
                }
            }
        }

        SeparatedNonEmpty::ast_impl::<E>(parser).map(resolve_precedence)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Ast)]
pub enum Operator {
    Arithmetic(ArithmeticOperator),
    Logic(LogicOperator),
    Comparator(Comparator),
}

/// Arithmetic Operations performed on numbers
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize_repr, Deserialize_repr, ToSchema, Ast,
)]
#[repr(u8)]
pub enum ArithmeticOperator {
    /// `+`
    #[ast(token = Token::Add)]
    Add = 0,
    /// `-`
    #[ast(token = Token::Subtract)]
    Subtract = 1,
    /// `*`
    #[ast(token = Token::Multiply)]
    Multiply = 2,
    /// `/`
    #[ast(token = Token::Divide)]
    Divide = 3,
}

/// Logic Operations performed on booleans
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize_repr, Deserialize_repr, ToSchema, Ast,
)]
#[repr(u8)]
pub enum LogicOperator {
    /// `&&`
    #[ast(token = Token::And)]
    And = 0,
    /// `||`
    #[ast(token = Token::Or)]
    Or = 1,
}

/// Comparison Operations performed on numbers
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize_repr,
    Deserialize_repr,
    ToSchema,
    VariantArray,
    Ast,
)]
#[repr(u8)]
pub enum Comparator {
    /// `==`
    #[ast(token = Token::Equal)]
    Equal = 0,
    /// `!=`
    #[ast(token = Token::NotEqual)]
    NotEqual = 1,
    /// `<`
    #[ast(token = Token::Less)]
    Less = 2,
    /// `<=`
    #[ast(token = Token::LessOrEqual)]
    LessOrEqual = 3,
    /// `>`
    #[ast(token = Token::Greater)]
    Greater = 4,
    /// `>=`
    #[ast(token = Token::GreaterOrEqual)]
    GreaterOrEqual = 5,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
pub enum Literal<'source> {
    UberIdentifier(UberIdentifier<'source>),
    Boolean(bool),
    Integer(i32),
    Float(OrderedFloat<f32>),
    String(&'source str),
    Constant(Constant),
}

// TODO EnumTryAs from strum fails to parse this enum, could otherwise simplify some compile impls
#[derive(Debug, Clone, Copy, PartialEq, Eq, Ast, EnumDiscriminants)]
#[strum_discriminants(derive(VariantArray))]
pub enum Constant {
    ClientTrigger(ClientTrigger),
    Skill(#[ast(with = "skill_ast::<E>")] Skill),
    Shard(#[ast(with = "shard_ast::<E>")] Shard),
    Teleporter(#[ast(with = "teleporter_ast::<E>")] Teleporter),
    WeaponUpgrade(#[ast(with = "weapon_upgrade_ast::<E>")] WeaponUpgrade),
    Equipment(#[ast(with = "constant_ast::<Equipment, E>")] Equipment),
    Area(#[ast(with = "constant_ast::<Area, E>")] Area),
    GenericIcon(#[ast(with = "constant_ast::<GenericIcon, E>")] GenericIcon),
    OpherIcon(#[ast(with = "constant_ast::<OpherIcon, E>")] OpherIcon),
    LupoIcon(#[ast(with = "constant_ast::<LupoIcon, E>")] LupoIcon),
    GromIcon(#[ast(with = "constant_ast::<GromIcon, E>")] GromIcon),
    TuleyIcon(#[ast(with = "constant_ast::<TuleyIcon, E>")] TuleyIcon),
    MapIcon(#[ast(with = "constant_ast::<MapIcon, E>")] MapIcon),
    EquipSlot(#[ast(with = "constant_ast::<EquipSlot, E>")] EquipSlot),
    WheelItemPosition(#[ast(with = "constant_ast::<WheelItemPosition, E>")] WheelItemPosition),
    Alignment(#[ast(with = "constant_ast::<Alignment, E>")] Alignment),
    HorizontalAnchor(#[ast(with = "constant_ast::<HorizontalAnchor, E>")] HorizontalAnchor),
    VerticalAnchor(#[ast(with = "constant_ast::<VerticalAnchor, E>")] VerticalAnchor),
    Corner(#[ast(with = "constant_ast::<Corner, E>")] Corner),
    CoordinateSystem(#[ast(with = "constant_ast::<CoordinateSystem, E>")] CoordinateSystem),
}

fn constant_ast<T, E: ErrorMode>(parser: &mut Parser<Tokenizer>) -> Option<T>
where
    T: FromStr<Err = String> + strum::VariantArray + Copy + Display,
{
    constant_ast_with_label::<T, _, E>(parser, |t| t.to_string())
}

fn skill_ast<E: ErrorMode>(parser: &mut Parser<Tokenizer>) -> Option<Skill> {
    constant_ast_with_label::<Skill, _, E>(parser, |skill| skill.code_name().to_string())
}

fn shard_ast<E: ErrorMode>(parser: &mut Parser<Tokenizer>) -> Option<Shard> {
    constant_ast_with_label::<Shard, _, E>(parser, |shard| shard.code_name().to_string())
}

fn teleporter_ast<E: ErrorMode>(parser: &mut Parser<Tokenizer>) -> Option<Teleporter> {
    constant_ast_with_label::<Teleporter, _, E>(parser, |tp| tp.code_name().to_string())
}

fn weapon_upgrade_ast<E: ErrorMode>(parser: &mut Parser<Tokenizer>) -> Option<WeaponUpgrade> {
    constant_ast_with_label::<WeaponUpgrade, _, E>(parser, |weapon_upgrade| {
        weapon_upgrade.code_name().to_string()
    })
}

fn constant_ast_with_label<T, F, E: ErrorMode>(
    parser: &mut Parser<Tokenizer>,
    mut f: F,
) -> Option<T>
where
    T: FromStr<Err = String> + strum::VariantArray + Copy,
    F: FnMut(T) -> String,
{
    let before = parser.position();

    let identifier = <Spanned<Identifier>>::ast_impl::<E>(parser)?;

    let option = E::consume_result(identifier.data.0.parse(), |_| {
        parser.errors.push(Error::all_failed(
            T::VARIANTS
                .iter()
                .map(|t| Error::new(ErrorKind::ExpectedToken(f(*t)), identifier.span.clone()))
                .collect(),
        ));
    });

    if option.is_none() {
        parser.jump(before);
    }

    option
}

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub enum UberIdentifier<'source> {
    Numeric(UberIdentifierNumeric),
    Name(UberIdentifierName<'source>),
}

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct UberIdentifierNumeric {
    pub group: Spanned<i32>,
    pub separator: Symbol<'|'>,
    pub member: Recoverable<Spanned<i32>, RecoverPass>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct UberIdentifierName<'source> {
    pub group: Spanned<Identifier<'source>>,
    pub period: Symbol<'.'>,
    pub member: Recoverable<Spanned<Identifier<'source>>, RecoverPass>,
    /// Names imported from logic may have a third part
    pub pickup: SpannedOption<UberIdentifierNamePickup<'source>>, // TODO this should be able to work with normal option
}

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct UberIdentifierNamePickup<'source> {
    pub period: Spanned<Symbol<'.'>>,
    pub identifier: Recoverable<Spanned<Identifier<'source>>, RecoverPass>,
}

#[derive(Debug, Clone, PartialEq, Eq, VariantNames, Ast, Span)]
#[strum(serialize_all = "snake_case")]
pub enum Command<'source> {
    // TODO have include be able to change the default config?
    Include(Spanned<Include>, CommandArgs<IncludeArgs<'source>>),
    IncludeIcon(Spanned<IncludeIcon>, CommandArgs<IncludeIconArgs<'source>>),
    BuiltinIcon(Spanned<BuiltinIcon>, CommandArgs<BuiltinIconArgs<'source>>),
    AugmentFun(Spanned<AugmentFun>, CommandArgs<AugmentFunArgs<'source>>),
    Export(Spanned<Export>, CommandArgs<ExportArgs<'source>>),
    Spawn(Spanned<Spawn>, CommandArgs<SpawnArgs<'source>>),
    Tags(
        Spanned<Tags>,
        CommandArgsCollection<SeparatedNonEmpty<TagsArg<'source>, Symbol<','>>>,
    ),
    DifficultyVisible(
        Spanned<DifficultyVisible>,
        CommandArgs<DifficultyVisibleArgs<'source>>,
    ),
    DifficultyLabel(
        Spanned<DifficultyLabel>,
        CommandArgs<DifficultyLabelArgs<'source>>,
    ),
    DifficultyConfirmation(
        Spanned<DifficultyConfirmation>,
        CommandArgs<DifficultyConfirmationArgs<'source>>,
    ),
    ConfigBoolean(
        Spanned<ConfigBoolean>,
        CommandArgs<ConfigBooleanArgs<'source>>,
    ),
    ConfigInteger(
        Spanned<ConfigInteger>,
        CommandArgs<ConfigIntegerArgs<'source>>,
    ),
    ConfigIntegerRange(
        Spanned<ConfigIntegerRange>,
        CommandArgs<Box<ConfigIntegerRangeArgs<'source>>>,
    ),
    ConfigFloat(Spanned<ConfigFloat>, CommandArgs<ConfigFloatArgs<'source>>),
    ConfigFloatRange(
        Spanned<ConfigFloatRange>,
        CommandArgs<Box<ConfigFloatRangeArgs<'source>>>,
    ),
    SetConfig(Spanned<SetConfig>, CommandArgs<SetConfigArgs<'source>>),
    State(Spanned<State>, CommandArgs<StateArgs<'source>>),
    Timer(Spanned<Timer>, CommandArgs<TimerArgs<'source>>),
    Let(Spanned<Let>, CommandArgs<LetArgs<'source>>),
    If(Spanned<If>, CommandIf<'source>),
    Repeat(Spanned<Repeat>, CommandRepeat<'source>),
    AddItem(Spanned<AddItem>, CommandArgs<AddItemArgs<'source>>),
    RemoveItem(Spanned<RemoveItem>, CommandArgs<RemoveItemArgs<'source>>),
    AddSpiritLight(
        Spanned<AddSpiritLight>,
        CommandArgs<AddSpiritLightArgs<'source>>,
    ),
    RemoveSpiritLight(
        Spanned<RemoveSpiritLight>,
        CommandArgs<RemoveSpiritLightArgs<'source>>,
    ),
    ItemData(Spanned<ItemData>, CommandArgs<Box<ItemDataArgs<'source>>>),
    ItemDataName(
        Spanned<ItemDataName>,
        CommandArgs<ItemDataNameArgs<'source>>,
    ),
    ItemDataPrice(
        Spanned<ItemDataPrice>,
        CommandArgs<ItemDataPriceArgs<'source>>,
    ),
    ItemDataDescription(
        Spanned<ItemDataDescription>,
        CommandArgs<ItemDataDescriptionArgs<'source>>,
    ),
    ItemDataIcon(
        Spanned<ItemDataIcon>,
        CommandArgs<ItemDataIconArgs<'source>>,
    ),
    ItemDataMapIcon(
        Spanned<ItemDataMapIcon>,
        CommandArgs<ItemDataMapIconArgs<'source>>,
    ),
    NoRandomPlacement(
        Spanned<NoRandomPlacement>,
        CommandArgs<NoRandomPlacementArgs<'source>>,
    ),
    RandomPlacementSlots(
        Spanned<RandomPlacementSlots>,
        CommandArgs<RandomPlacementSlotsArgs<'source>>,
    ),
    SetLogicState(
        Spanned<SetLogicState>,
        CommandArgs<SetLogicStateArgs<'source>>,
    ),
    OnlySimulation(Spanned<OnlySimulation>, CommandOnlySimulation<'source>),
    Preplace(Spanned<Preplace>, CommandArgs<PreplaceArgs<'source>>),
    AreaOf(Spanned<AreaOf>, CommandArgs<AreaOfArgs<'source>>),
    ItemOn(Spanned<ItemOn>, CommandArgs<ItemOnArgs<'source>>),
    CountInArea(
        Spanned<CountInArea>,
        CommandArgs<Box<CountInAreaArgs<'source>>>,
    ),
    RandomBoolean(
        Spanned<RandomBoolean>,
        CommandArgs<RandomBooleanArgs<'source>>,
    ),
    RandomInteger(
        Spanned<RandomInteger>,
        CommandArgs<RandomIntegerArgs<'source>>,
    ),
    RandomFloat(Spanned<RandomFloat>, CommandArgs<RandomFloatArgs<'source>>),
    RandomPool(Spanned<RandomPool>, CommandArgs<RandomPoolArgs<'source>>),
    RandomFromPool(
        Spanned<RandomFromPool>,
        CommandArgs<RandomFromPoolArgs<'source>>,
    ),
}

pub type CommandArgsCollection<Args> = Recoverable<Delimited<'(', Args, ')'>, RecoverContent>;
pub type CommandArgs<Args> = CommandArgsCollection<Once<Args>>;
pub type CommandArg<T> =
    Recoverable<(Symbol<','>, Recoverable<T, RecoverCommandArg>), RecoverCommandArg>;

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct Include;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct IncludeArgs<'source> {
    pub path: Spanned<&'source str>,
    pub imports: Spanned<Option<(Symbol<','>, IncludeArgsImports<'source>)>>,
}

pub type IncludeArgsImports<'source> =
    Separated<Recoverable<IncludeImport<'source>, RecoverSkipExpression>, Symbol<','>>;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct IncludeImport<'source> {
    pub identifier: Spanned<Identifier<'source>>,
    pub rename: SpannedOption<(Spanned<As>, Spanned<Identifier<'source>>)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(token = Token::As)]
pub struct As;

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct IncludeIcon;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct IncludeIconArgs<'source> {
    pub identifier: Spanned<Identifier<'source>>,
    pub path: CommandArg<Spanned<&'source str>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct BuiltinIcon;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct BuiltinIconArgs<'source> {
    pub identifier: Spanned<Identifier<'source>>,
    pub path: CommandArg<Spanned<&'source str>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct AugmentFun;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct AugmentFunArgs<'source> {
    pub identifier: Spanned<Identifier<'source>>,
    pub signature: FunctionSignature<'source>,
    pub action: CommandArg<Action<'source>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct Export;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ExportArgs<'source>(pub Spanned<Identifier<'source>>);

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct Spawn;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct SpawnArgs<'source> {
    pub x: Expression<'source>,
    pub y: CommandArg<Expression<'source>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct Tags;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct TagsArg<'source>(pub Expression<'source>);

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct DifficultyVisible;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct DifficultyVisibleArgs<'source> {
    pub difficulty: Spanned<GameDifficulty>,
    pub visible: CommandArg<Expression<'source>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct DifficultyLabel;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct DifficultyLabelArgs<'source> {
    pub difficulty: Spanned<GameDifficulty>,
    pub label: CommandArg<Expression<'source>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct DifficultyConfirmation;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct DifficultyConfirmationArgs<'source> {
    pub difficulty: Spanned<GameDifficulty>,
    pub confirmation_message: CommandArg<Expression<'source>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Ast, Display, VariantArray)]
pub enum GameDifficulty {
    Easy,
    Normal,
    Hard,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct ConfigBoolean;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ConfigBooleanArgs<'source>(pub ConfigArgs<'source>);

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct ConfigInteger;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ConfigIntegerArgs<'source>(pub ConfigArgs<'source>);

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct ConfigIntegerRange;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ConfigIntegerRangeArgs<'source>(pub ConfigRangeArgs<'source>);

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct ConfigFloat;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ConfigFloatArgs<'source>(pub ConfigArgs<'source>);

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct ConfigFloatRange;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ConfigFloatRangeArgs<'source>(pub ConfigRangeArgs<'source>);

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ConfigArgs<'source> {
    pub identifier: Spanned<Identifier<'source>>,
    pub default: CommandArg<Spanned<Literal<'source>>>,
    pub name: CommandArg<Spanned<&'source str>>,
    pub description: SpannedOption<(Symbol<','>, Spanned<&'source str>)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ConfigRangeArgs<'source> {
    pub identifier: Spanned<Identifier<'source>>,
    pub default: CommandArg<Spanned<Literal<'source>>>,
    pub min: CommandArg<Spanned<Literal<'source>>>,
    pub max: CommandArg<Spanned<Literal<'source>>>,
    pub name: CommandArg<Spanned<&'source str>>,
    pub description: SpannedOption<(Symbol<','>, Spanned<&'source str>)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Ast, Display, VariantArray)]
pub enum ConfigType {
    Boolean,
    Integer,
    Float,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct SetConfig;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct SetConfigArgs<'source> {
    pub snippet_name: Spanned<&'source str>,
    pub identifier: CommandArg<Spanned<Identifier<'source>>>,
    // TODO weird to have a string here, this ties into the whole preprocessing conundrum...
    pub value: CommandArg<Spanned<&'source str>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct State;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct StateArgs<'source> {
    pub identifier: Spanned<Identifier<'source>>,
    pub ty: CommandArg<Spanned<UberStateType>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Ast, Display, VariantArray)]
pub enum UberStateType {
    Boolean,
    Integer,
    Float,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct Timer;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct TimerArgs<'source> {
    pub toggle_identifier: Spanned<Identifier<'source>>,
    pub timer_identifier: CommandArg<Spanned<Identifier<'source>>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct Let;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct LetArgs<'source> {
    pub identifier: Spanned<Identifier<'source>>,
    pub value: CommandArg<Expression<'source>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct CommandIf<'source> {
    pub condition: Expression<'source>,
    pub contents: NestedContent<'source>,
}

pub type NestedContent<'source> =
    Delimited<'{', Vec<Recoverable<Content<'source>, RecoverContent>>, '}'>;

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct Repeat;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct CommandRepeat<'source> {
    pub amount: Expression<'source>,
    pub contents: NestedContent<'source>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct AddItem;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct AddItemArgs<'source>(pub ChangeItemPoolArgs<'source>);

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct RemoveItem;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct RemoveItemArgs<'source>(pub ChangeItemPoolArgs<'source>);

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ChangeItemPoolArgs<'source> {
    pub item: Action<'source>,
    pub amount: SpannedOption<(Symbol<','>, Expression<'source>)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct AddSpiritLight;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct AddSpiritLightArgs<'source>(pub Expression<'source>);

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct RemoveSpiritLight;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct RemoveSpiritLightArgs<'source>(pub Expression<'source>);

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct ItemData;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ItemDataArgs<'source> {
    pub item: Action<'source>,
    pub name: CommandArg<Expression<'source>>,
    pub price: CommandArg<Expression<'source>>, // TODO why isn't the description after the name?
    pub description: CommandArg<Expression<'source>>,
    pub icon: CommandArg<Expression<'source>>,
    pub map_icon: CommandArg<Expression<'source>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct ItemDataName;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ItemDataNameArgs<'source> {
    pub item: Action<'source>,
    pub name: CommandArg<Expression<'source>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct ItemDataPrice;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ItemDataPriceArgs<'source> {
    pub item: Action<'source>,
    pub price: CommandArg<Expression<'source>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct ItemDataDescription;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ItemDataDescriptionArgs<'source> {
    pub item: Action<'source>,
    pub description: CommandArg<Expression<'source>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct ItemDataIcon;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ItemDataIconArgs<'source> {
    pub item: Action<'source>,
    pub icon: CommandArg<Expression<'source>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct ItemDataMapIcon;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ItemDataMapIconArgs<'source> {
    pub item: Action<'source>,
    pub map_icon: CommandArg<Expression<'source>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct NoRandomPlacement;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct NoRandomPlacementArgs<'source> {
    pub location: Expression<'source>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct RandomPlacementSlots;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct RandomPlacementSlotsArgs<'source> {
    pub location: Expression<'source>,
    pub slots: CommandArg<Expression<'source>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct SetLogicState;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct SetLogicStateArgs<'source>(pub Spanned<&'source str>);

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct OnlySimulation;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct CommandOnlySimulation<'source>(pub Delimited<'{', Vec<EventContent<'source>>, '}'>);

// TODO No good recovery strategies that make sure not to escape Delimited...
pub type EventContent<'source> = (Spanned<On>, Event<'source>);

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct Preplace;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct PreplaceArgs<'source> {
    pub item: Action<'source>,
    pub area: SpannedOption<(Symbol<','>, Expression<'source>)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct AreaOf;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct AreaOfArgs<'source> {
    pub identifier: Spanned<Identifier<'source>>,
    pub item: CommandArg<Action<'source>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct ItemOn;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct ItemOnArgs<'source> {
    pub identifier: Spanned<Identifier<'source>>,
    pub trigger: CommandArg<Trigger<'source>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct CountInArea;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct CountInAreaArgs<'source> {
    pub area_bindings: Delimited<
        '[',
        Punctuated<Delimited<'(', Once<CountInAreaBinding<'source>>, ')'>, ','>,
        ']',
    >,
    pub items: CommandArg<Delimited<'[', Punctuated<Action<'source>, ','>, ']'>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct CountInAreaBinding<'source> {
    pub identifier: Spanned<Identifier<'source>>,
    pub area: CommandArg<Expression<'source>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct RandomBoolean;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct RandomBooleanArgs<'source> {
    pub identifier: Spanned<Identifier<'source>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct RandomInteger;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct RandomIntegerArgs<'source>(pub RandomNumberArgs<'source>);

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct RandomFloat;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct RandomFloatArgs<'source>(pub RandomNumberArgs<'source>);

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct RandomNumberArgs<'source> {
    pub identifier: Spanned<Identifier<'source>>,
    pub min: CommandArg<Expression<'source>>,
    pub max: CommandArg<Expression<'source>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct RandomPool;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct RandomPoolArgs<'source> {
    pub identifier: Spanned<Identifier<'source>>,
    pub ty: CommandArg<Spanned<Type>>,
    pub values: CommandArg<Delimited<'[', Punctuated<Expression<'source>, ','>, ']'>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct RandomFromPool;

#[derive(Debug, Clone, PartialEq, Eq, Ast, Span)]
pub struct RandomFromPoolArgs<'source> {
    pub identifier: Spanned<Identifier<'source>>,
    pub pool_identifier: CommandArg<Spanned<Identifier<'source>>>,
}

#[derive(Debug, Clone, PartialEq, Eq, VariantNames, Ast, Span)]
#[strum(serialize_all = "snake_case")]
pub enum Annotation<'source> {
    Hidden(Spanned<Hidden>),
    Name(Spanned<Name>, CommandArgs<Spanned<&'source str>>),
    Category(Spanned<Category>, CommandArgs<Spanned<&'source str>>),
    Description(Spanned<Description>, CommandArgs<Spanned<&'source str>>),
}

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct Hidden;

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct Name;

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct Category;

#[derive(Debug, Clone, PartialEq, Eq, Ast)]
#[ast(case = "snake_case")]
pub struct Description;
