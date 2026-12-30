use std::{ops::Range, sync::LazyLock};

use crate::seed::cache::CacheValues;
use tower_lsp::lsp_types::{CompletionItem, CompletionItemKind, CompletionItemLabelDetails};
use wotw_seedgen_data::{
    parse::{
        Delimited, Identifier, Once, Punctuated, Recoverable, SpanEnd, SpanStart, Spanned,
        SpannedOption,
    },
    seed_language::{
        ast::{
            Action, ActionCondition, AddItemArgs, AddSpiritLightArgs, Annotation, AreaOfArgs,
            AugmentFunArgs, ChangeItemPoolArgs, Command, CommandArg, CommandIf,
            CommandOnlySimulation, CommandRepeat, ConfigArgs, ConfigBooleanArgs, ConfigFloatArgs,
            ConfigFloatRangeArgs, ConfigIntegerArgs, ConfigIntegerRangeArgs, ConfigRangeArgs,
            ConfigType, ConstantDiscriminants, Content, CountInAreaArgs, CountInAreaBinding,
            DifficultyConfirmationArgs, DifficultyLabelArgs, DifficultyVisibleArgs, Event,
            EventBinding, EventBindingContent, Expression, ExpressionValue, FunctionCall,
            FunctionDefinition, GameDifficulty, GameEvent, ItemDataArgs, ItemDataDescriptionArgs,
            ItemDataIconArgs, ItemDataMapIconArgs, ItemDataNameArgs, ItemDataPriceArgs, ItemOnArgs,
            LetArgs, Literal, NoRandomPlacementArgs, Operation, PreplaceArgs, RandomFloatArgs,
            RandomIntegerArgs, RandomNumberArgs, RandomPlacementSlotsArgs, RandomPoolArgs,
            RemoveItemArgs, RemoveSpiritLightArgs, SeparatedNonEmpty, SetConfigArgs, Snippet, Span,
            SpawnArgs, StateArgs, TagsArg, UberIdentifier, UberIdentifierName,
            UberIdentifierNumeric, UberStateChangeEvent, UberStateEvent, UberStateType, WheelEvent,
        },
        compile::FunctionIdentifier,
        types::Type,
    },
    Alignment, Area, CoordinateSystem, Corner, EquipSlot, Equipment, GenericIcon, GromIcon,
    HorizontalAnchor, InputAction, LupoIcon, MapIcon, OpherIcon, Shard, Skill, Teleporter,
    TuleyIcon, VariantNames, VerticalAnchor, WeaponUpgrade, WheelItemPosition,
};

// TODO add controlflow functionality to handler trait and use it here?

pub trait Completion {
    fn completion(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>>;
}

trait CompletionInSpan: Span {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>>;

    fn span_checked_completion(
        &self,
        span: Range<usize>,
        index: usize,
        cache: &CacheValues,
    ) -> Option<Vec<CompletionItem>> {
        // index is the cursor position, we want to offer completions for whatever was typed before.
        if span.contains(&(index - 1)) {
            self.completion_in_span(index, cache)
        } else {
            None
        }
    }
}

impl<T> Completion for T
where
    T: CompletionInSpan,
{
    fn completion(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.span_checked_completion(self.span(), index, cache)
    }
}

trait ErrCompletion {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem>;
}

fn keyword_completion(keyword: &str) -> CompletionItem {
    CompletionItem {
        label: keyword.to_string(),
        kind: Some(CompletionItemKind::KEYWORD),
        ..Default::default()
    }
}

impl<T> CompletionInSpan for Box<T>
where
    T: Completion + Span,
{
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        (**self).completion(index, cache)
    }
}

impl<T> ErrCompletion for Box<T>
where
    T: ErrCompletion,
{
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        T::err_completion(cache)
    }
}

impl<T> Completion for Option<T>
where
    T: Completion,
{
    fn completion(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.as_ref().and_then(|t| t.completion(index, cache))
    }
}

impl<T> Completion for SpannedOption<T>
where
    T: Completion,
{
    fn completion(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.as_option().and_then(|t| t.completion(index, cache))
    }
}

impl<T> Completion for Vec<T>
where
    T: Completion + ErrCompletion,
{
    fn completion(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.iter()
            .find_map(|item| item.completion(index, cache))
            .or_else(|| Some(T::err_completion(cache)))
    }
}

impl<T> ErrCompletion for Vec<T>
where
    T: ErrCompletion,
{
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        T::err_completion(cache)
    }
}

impl<Open, Content, Close> CompletionInSpan for Delimited<Open, Content, Close>
where
    Open: SpanStart,
    Content: Completion + ErrCompletion,
    Close: SpanEnd,
{
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.content
            .completion(index, cache)
            .or_else(|| Some(Content::err_completion(cache)))
    }
}

impl<Open, Content, Close> ErrCompletion for Delimited<Open, Content, Close> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![]
    }
}

impl<Item, Punctuation> Completion for Punctuated<Item, Punctuation>
where
    Item: Completion,
{
    fn completion(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.iter().find_map(|item| item.completion(index, cache))
    }
}

impl<Item, Punctuation> ErrCompletion for Punctuated<Item, Punctuation>
where
    Item: ErrCompletion,
{
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Item::err_completion(cache)
    }
}

impl<Item, Separator> CompletionInSpan for SeparatedNonEmpty<Item, Separator>
where
    Item: Completion + SpanStart + SpanEnd,
{
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.iter().find_map(|item| item.completion(index, cache))
    }
}

impl<Item, Separator> ErrCompletion for SeparatedNonEmpty<Item, Separator>
where
    Item: ErrCompletion,
{
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Item::err_completion(cache)
    }
}

impl<V> CompletionInSpan for Once<V>
where
    V: Completion + Span,
{
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.0.completion(index, cache)
    }
}

impl<V> ErrCompletion for Once<V>
where
    V: ErrCompletion,
{
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        V::err_completion(cache)
    }
}

impl<V, R> CompletionInSpan for Recoverable<V, R>
where
    V: Completion + ErrCompletion + Span,
{
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        match &self.value {
            SpannedOption::None(_) => Some(V::err_completion(cache)),
            SpannedOption::Some(value) => value.completion(index, cache),
        }
    }
}

impl<V, R> ErrCompletion for Recoverable<V, R>
where
    V: ErrCompletion,
{
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        V::err_completion(cache)
    }
}

impl<T> CompletionInSpan for Spanned<T>
where
    T: Completion,
{
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.data.completion(index, cache)
    }
}

impl<T> ErrCompletion for Spanned<T>
where
    T: ErrCompletion,
{
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        T::err_completion(cache)
    }
}

impl<T> Completion for CommandArg<T>
where
    T: Completion + ErrCompletion + Span,
{
    fn completion(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.value
            .as_option()
            .and_then(|(_, t)| t.completion(index, cache))
    }
}

impl Completion for Identifier<'_> {
    fn completion(&self, _index: usize, _cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        // TODO offer identifiers in scope
        None
    }
}

impl CompletionInSpan for UberIdentifier<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        match self {
            UberIdentifier::Numeric(uber_identifier_numeric) => {
                uber_identifier_numeric.completion(index, cache)
            }
            UberIdentifier::Name(uber_identifier_name) => {
                uber_identifier_name.completion(index, cache)
            }
        }
    }
}

impl CompletionInSpan for UberIdentifierNumeric {
    fn completion_in_span(
        &self,
        _index: usize,
        cache: &CacheValues,
    ) -> Option<Vec<CompletionItem>> {
        cache
            .uber_identifier_completion
            .numeric
            .members
            .get(&self.group.data)
            .cloned()
    }
}

impl CompletionInSpan for UberIdentifierName<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        if index <= self.group.span.end {
            return Some(cache.uber_identifier_completion.name.groups.clone());
        }

        let member_completion = cache
            .uber_identifier_completion
            .name
            .members
            .get(self.group.data.0)?;

        if (self.group.span.end..self.member.span_end()).contains(&(index - 1)) {
            return Some(member_completion.members.clone());
        }

        let member = self.member.value.as_option()?;
        member_completion.pickups.get(member.data.0).cloned()
    }
}

fn function_completion() -> Vec<CompletionItem> {
    // TODO abstract with enum_member_completion
    FunctionIdentifier::VARIANTS
        .into_iter()
        .map(|function_identifier| CompletionItem {
            label: function_identifier.to_string(),
            kind: Some(CompletionItemKind::FUNCTION),
            ..Default::default()
        })
        .collect()
}

fn enum_member_completions<T>(variants: &[T]) -> Vec<CompletionItem>
where
    T: ToString,
{
    variants
        .iter()
        .map(|variant| CompletionItem {
            label: variant.to_string(),
            ..Default::default()
        })
        .collect()
}

fn enum_member_completions_detailed<T>(variants: &[T], detail: &str) -> Vec<CompletionItem>
where
    T: ToString,
{
    variants
        .iter()
        .map(|variant| CompletionItem {
            label: variant.to_string(),
            label_details: Some(CompletionItemLabelDetails {
                detail: Some(format!(" ({detail})")),
                ..Default::default()
            }),
            kind: Some(CompletionItemKind::ENUM_MEMBER),
            ..Default::default()
        })
        .collect()
}

fn enum_member_completions_full<T, F, D>(
    variants: &[T],
    detail: &str,
    description: F,
) -> Vec<CompletionItem>
where
    T: ToString,
    F: FnMut(&T) -> D,
    D: ToString,
{
    enum_member_completions_full_with_label(variants, detail, T::to_string, description)
}

fn enum_member_completions_full_with_label<T, FL, FD, D>(
    variants: &[T],
    detail: &str,
    mut label: FL,
    mut description: FD,
) -> Vec<CompletionItem>
where
    FL: FnMut(&T) -> String,
    FD: FnMut(&T) -> D,
    D: ToString,
{
    variants
        .iter()
        .map(|variant| CompletionItem {
            label: label(variant),
            label_details: Some(CompletionItemLabelDetails {
                detail: Some(format!(" ({detail})")),
                description: Some(description(variant).to_string()),
            }),
            kind: Some(CompletionItemKind::ENUM_MEMBER),
            ..Default::default()
        })
        .collect()
}

static CLIENT_EVENT_COMPLETION: LazyLock<Vec<CompletionItem>> =
    LazyLock::new(|| enum_member_completions_detailed(&GameEvent::VARIANTS, "GameEvent"));

static SKILL_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full_with_label(
        &Skill::VARIANTS,
        "Skill",
        |skill| skill.code_name().to_string(),
        |skill| *skill as u8,
    )
});

static SHARD_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full_with_label(
        &Shard::VARIANTS,
        "Shard",
        |shard| shard.code_name().to_string(),
        |shard| *shard as u8,
    )
});

static TELEPORTER_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full_with_label(
        &Teleporter::VARIANTS,
        "Teleporter",
        |tp| tp.code_name().to_string(),
        |tp| *tp as u8,
    )
});

static WEAPON_UPGRADE_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full_with_label(
        &WeaponUpgrade::VARIANTS,
        "WeaponUpgrade",
        |weapon_upgrade| weapon_upgrade.code_name().to_string(),
        |weapon_upgrade| *weapon_upgrade as u8,
    )
});

static EQUIPMENT_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full(&Equipment::VARIANTS, "Equipment", |equipment| {
        *equipment as u8
    })
});

static ZONE_COMPLETION: LazyLock<Vec<CompletionItem>> =
    LazyLock::new(|| enum_member_completions_full(&Area::VARIANTS, "Area", |area| *area as u8));

static GENERIC_ICON_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full(&GenericIcon::VARIANTS, "GenericIcon", |generic_icon| {
        *generic_icon as u8
    })
});

static OPHER_ICON_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full(&OpherIcon::VARIANTS, "OpherIcon", |opher_icon| {
        *opher_icon as u8
    })
});

static LUPO_ICON_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full(&LupoIcon::VARIANTS, "LupoIcon", |lupo_icon| {
        *lupo_icon as u8
    })
});

static GROM_ICON_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full(&GromIcon::VARIANTS, "GromIcon", |grom_icon| {
        *grom_icon as u8
    })
});

static TULEY_ICON_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full(&TuleyIcon::VARIANTS, "TuleyIcon", |tuley_icon| {
        *tuley_icon as u8
    })
});

static MAP_ICON_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full(&MapIcon::VARIANTS, "MapIcon", |map_icon| *map_icon as u8)
});

static EQUIP_SLOT_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full(&EquipSlot::VARIANTS, "EquipSlot", |equip_slot| {
        *equip_slot as u8
    })
});

static WHEEL_ITEM_POSITION_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full(
        &WheelItemPosition::VARIANTS,
        "WheelItemPosition",
        |wheel_item_position| *wheel_item_position as u8,
    )
});

static ALIGNMENT_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full(&Alignment::VARIANTS, "Alignment", |alignment| {
        *alignment as u8
    })
});

static HORIZONTAL_ANCHOR_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full(
        &HorizontalAnchor::VARIANTS,
        "HorizontalAnchor",
        |horizontal_anchor| *horizontal_anchor as u8,
    )
});

static VERTICAL_ANCHOR_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full(
        &VerticalAnchor::VARIANTS,
        "VerticalAnchor",
        |vertical_anchor| *vertical_anchor as u8,
    )
});

static CORNER_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full(&Corner::VARIANTS, "Corner", |corner| *corner as u8)
});

static COORDINATE_SYSTEM_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    enum_member_completions_full(
        &CoordinateSystem::VARIANTS,
        "CoordinateSystem",
        |coordinate_system| *coordinate_system as u8,
    )
});

static CONSTANT_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    ConstantDiscriminants::VARIANTS
        .iter()
        .copied()
        .flat_map(constant_member_completion)
        .collect()
});

fn constant_member_completion(kind: ConstantDiscriminants) -> Vec<CompletionItem> {
    match kind {
        ConstantDiscriminants::GameEvent => CLIENT_EVENT_COMPLETION.clone(),
        ConstantDiscriminants::Skill => SKILL_COMPLETION.clone(),
        ConstantDiscriminants::Shard => SHARD_COMPLETION.clone(),
        ConstantDiscriminants::Teleporter => TELEPORTER_COMPLETION.clone(),
        ConstantDiscriminants::WeaponUpgrade => WEAPON_UPGRADE_COMPLETION.clone(),
        ConstantDiscriminants::Equipment => EQUIPMENT_COMPLETION.clone(),
        ConstantDiscriminants::Area => ZONE_COMPLETION.clone(),
        ConstantDiscriminants::GenericIcon => GENERIC_ICON_COMPLETION.clone(),
        ConstantDiscriminants::OpherIcon => OPHER_ICON_COMPLETION.clone(),
        ConstantDiscriminants::LupoIcon => LUPO_ICON_COMPLETION.clone(),
        ConstantDiscriminants::GromIcon => GROM_ICON_COMPLETION.clone(),
        ConstantDiscriminants::TuleyIcon => TULEY_ICON_COMPLETION.clone(),
        ConstantDiscriminants::MapIcon => MAP_ICON_COMPLETION.clone(),
        ConstantDiscriminants::EquipSlot => EQUIP_SLOT_COMPLETION.clone(),
        ConstantDiscriminants::WheelItemPosition => WHEEL_ITEM_POSITION_COMPLETION.clone(),
        ConstantDiscriminants::Alignment => ALIGNMENT_COMPLETION.clone(),
        ConstantDiscriminants::HorizontalAnchor => HORIZONTAL_ANCHOR_COMPLETION.clone(),
        ConstantDiscriminants::VerticalAnchor => VERTICAL_ANCHOR_COMPLETION.clone(),
        ConstantDiscriminants::Corner => CORNER_COMPLETION.clone(),
        ConstantDiscriminants::CoordinateSystem => COORDINATE_SYSTEM_COMPLETION.clone(),
    }
}

static ACTION_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(|| {
    // Important: we use this "if" in first position as a marker in UberStateEvent::completion
    let mut completion = vec![keyword_completion("if")];

    completion.append(&mut FUNCTION_COMPLETION.clone());

    completion
});

static FUNCTION_COMPLETION: LazyLock<Vec<CompletionItem>> = LazyLock::new(function_completion);

fn expression_completion(cache: &CacheValues) -> Vec<CompletionItem> {
    // Important: we use the "if" from ACTION_COMPLETION in first position as a marker in UberStateEvent::completion
    let mut completion = ACTION_COMPLETION.clone();

    completion.append(&mut CONSTANT_COMPLETION.clone());

    completion.append(&mut cache.uber_identifier_completion.numeric.groups.clone());
    completion.append(&mut cache.uber_identifier_completion.name.groups.clone());

    completion
}

impl CompletionInSpan for Expression<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        match self {
            Expression::Value(value) => value.completion(index, cache),
            Expression::Operation(operation) => operation.completion(index, cache),
        }
    }
}

impl ErrCompletion for Expression<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        expression_completion(cache)
    }
}

impl CompletionInSpan for Operation<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.left
            .completion(index, cache)
            .or_else(|| self.right.completion(index, cache))
    }
}

impl CompletionInSpan for ExpressionValue<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        match self {
            ExpressionValue::Group(group) => group.completion(index, cache),
            ExpressionValue::Action(action) => action.completion(index, cache),
            ExpressionValue::Literal(literal) => literal_completion(literal, index, cache),
            ExpressionValue::Identifier(identifier) => {
                // Important: we use the "if" from EXPRESSION_COMPLETION in first position as a marker in UberStateEvent::completion
                let mut completion = expression_completion(cache);

                if let Some(mut identifier_completion) = identifier.completion(index, cache) {
                    completion.append(&mut identifier_completion);
                }

                Some(completion)
            }
        }
    }
}

impl CompletionInSpan for Action<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        match self {
            Action::Condition(_, condition) => condition.completion(index, cache),
            Action::Function(function_call) => function_call.completion(index, cache),
            Action::Multi(multi) => multi.completion(index, cache),
        }
    }
}

impl ErrCompletion for Action<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        ACTION_COMPLETION.clone()
    }
}

impl CompletionInSpan for ActionCondition<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.condition
            .completion(index, cache)
            .or_else(|| self.action.completion(index, cache))
    }
}

impl CompletionInSpan for FunctionCall<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.parameters.completion(index, cache)
    }
}

fn literal_completion(
    literal: &Spanned<Literal>,
    index: usize,
    cache: &CacheValues,
) -> Option<Vec<CompletionItem>> {
    match &literal.data {
        Literal::UberIdentifier(uber_identifier) => uber_identifier.completion(index, cache),
        Literal::Integer(_) => Some(cache.uber_identifier_completion.numeric.groups.clone()),
        Literal::String(string) => string_literal_completion(string, literal.span.start, index),
        Literal::Constant(_) => Some(CONSTANT_COMPLETION.clone()),
        Literal::Boolean(_) | Literal::Float(_) => None,
    }
}

static INPUT_ACTION_COMPLETION: LazyLock<Vec<CompletionItem>> =
    LazyLock::new(|| enum_member_completions(&InputAction::VARIANTS));

fn string_literal_completion(
    string: &str,
    literal_start: usize,
    index: usize,
) -> Option<Vec<CompletionItem>> {
    // 1 is for the string delimiter
    let index_in_string = index - (literal_start + 1);
    let string_until_index = string.get(..index_in_string)?;

    let action_start = string_until_index.rfind('[')? + 1;

    if string[action_start..index_in_string].contains(']') {
        return None;
    }

    Some(INPUT_ACTION_COMPLETION.clone())
}

impl Completion for Snippet<'_> {
    fn completion(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.contents
            .iter()
            .find_map(|content| content.completion(index, cache))
    }
}

impl ErrCompletion for Snippet<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        unreachable!() // Snippet parsing cannot fail
    }
}

static CONTENT_COMPLETION: LazyLock<Vec<CompletionItem>> =
    LazyLock::new(|| enum_member_completions(&["on", "fun"]));

impl CompletionInSpan for Content<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        match self {
            Content::EventBinding(on, event_binding) => {
                event_binding.span_checked_completion((on, event_binding).span(), index, cache)
            }
            Content::Function(fun, function_definition) => function_definition
                .span_checked_completion((fun, function_definition).span(), index, cache),
            Content::Command(s, command) => {
                command.span_checked_completion((s, command).span(), index, cache)
            }
            Content::Annotation(s, annotation) => {
                annotation.span_checked_completion((s, annotation).span(), index, cache)
            }
        }
    }
}

impl ErrCompletion for Content<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        CONTENT_COMPLETION.clone()
    }
}

fn event(cache: &CacheValues) -> Vec<CompletionItem> {
    // TODO we have more now?
    let mut completion = vec![keyword_completion("change")];

    completion.append(&mut expression_completion(cache));

    completion
}

impl CompletionInSpan for EventBinding<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.event
            .completion(index, cache)
            .or_else(|| self.action.completion(index, cache))
    }
}

impl ErrCompletion for EventBinding<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        event(cache)
    }
}

impl CompletionInSpan for Event<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        match self {
            Event::Game(_) => None,
            Event::Shape(..) => None,
            Event::Wheel(wheel, event) => {
                event.span_checked_completion((wheel, event).span(), index, cache)
            }
            Event::UberState(event) => event.completion(index, cache),
        }
    }
}

impl ErrCompletion for Event<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        event(cache)
    }
}

impl Completion for WheelEvent<'_> {
    fn completion(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.position.completion(index, cache)
    }
}

impl ErrCompletion for WheelEvent<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        Vec::new()
    }
}

impl Completion for UberStateEvent<'_> {
    fn completion(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        match self {
            UberStateEvent::Change(change, binding) => {
                binding.span_checked_completion((change, binding).span(), index, cache)
            }
            UberStateEvent::Condition(condition) => {
                let mut completion = condition.completion(index, cache).unwrap_or_default();

                // If we are returning identifier completions, add relevant non expression completions
                if completion.first().is_some_and(|item| item.label == "if") {
                    completion.push(keyword_completion("change"));
                }

                Some(completion)
            }
        }
    }
}

impl CompletionInSpan for UberStateChangeEvent<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        match self {
            UberStateChangeEvent::UberIdentifier(uber_identifier) => {
                uber_identifier.completion(index, cache)
            }
            UberStateChangeEvent::Identifier(identifier) => {
                let mut completion = cache.uber_identifier_completion.name.groups.clone();

                if let Some(mut identifier_completion) = identifier.completion(index, cache) {
                    completion.append(&mut identifier_completion);
                }

                Some(completion)
            }
        }
    }
}

impl ErrCompletion for UberStateChangeEvent<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        // Failure means there was no identifier, so only numeric completions may be relevant
        cache.uber_identifier_completion.numeric.groups.clone()
    }
}

impl CompletionInSpan for FunctionDefinition<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.actions.completion(index, cache)
    }
}

impl ErrCompletion for FunctionDefinition<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![]
    }
}

static COMMAND_COMPLETION: LazyLock<Vec<CompletionItem>> =
    LazyLock::new(|| enum_member_completions(Command::VARIANTS));

impl CompletionInSpan for Command<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        // TODO need more recoveries inside commands for useful completions
        match self {
            Command::Include(_, _) => None, // TODO completions for files available in the workspace and identifiers contained in imported snippets
            Command::IncludeIcon(_, _) | Command::BuiltinIcon(_, _) => None, // TODO identifier and icon path completions
            Command::AugmentFun(augment_fun, args) => {
                args.span_checked_completion((augment_fun, args).span(), index, cache)
            }
            Command::Export(_, _) => None, // TODO identifier completions
            Command::Spawn(spawn, args) => {
                args.span_checked_completion((spawn, args).span(), index, cache)
            }
            Command::Tags(tags, args) => {
                args.span_checked_completion((tags, args).span(), index, cache)
            }
            Command::DifficultyVisible(difficulty_visible, args) => {
                args.span_checked_completion((difficulty_visible, args).span(), index, cache)
            }
            Command::DifficultyLabel(difficulty_label, args) => {
                args.span_checked_completion((difficulty_label, args).span(), index, cache)
            }
            Command::DifficultyConfirmation(difficulty_confirmation, args) => {
                args.span_checked_completion((difficulty_confirmation, args).span(), index, cache)
            }
            Command::ConfigBoolean(config, args) => {
                args.span_checked_completion((config, args).span(), index, cache)
            }
            Command::ConfigInteger(config, args) => {
                args.span_checked_completion((config, args).span(), index, cache)
            }
            Command::ConfigIntegerRange(config, args) => {
                args.span_checked_completion((config, args).span(), index, cache)
            }
            Command::ConfigFloat(config, args) => {
                args.span_checked_completion((config, args).span(), index, cache)
            }
            Command::ConfigFloatRange(config, args) => {
                args.span_checked_completion((config, args).span(), index, cache)
            }
            Command::SetConfig(set_config, args) => {
                args.span_checked_completion((set_config, args).span(), index, cache)
            }
            Command::State(state, args) => {
                args.span_checked_completion((state, args).span(), index, cache)
            }
            Command::Timer(_, _) => None,
            Command::Let(r#let, args) => {
                args.span_checked_completion((r#let, args).span(), index, cache)
            }
            Command::If(r#if, args) => {
                args.span_checked_completion((r#if, args).span(), index, cache)
            }
            Command::Repeat(repeat, args) => {
                args.span_checked_completion((repeat, args).span(), index, cache)
            }
            Command::AddItem(add_item, args) => {
                args.span_checked_completion((add_item, args).span(), index, cache)
            }
            Command::RemoveItem(remove_item, args) => {
                args.span_checked_completion((remove_item, args).span(), index, cache)
            }
            Command::AddSpiritLight(add_spirit_light, args) => {
                args.span_checked_completion((add_spirit_light, args).span(), index, cache)
            }
            Command::RemoveSpiritLight(remove_spirit_light, args) => {
                args.span_checked_completion((remove_spirit_light, args).span(), index, cache)
            }
            Command::ItemData(item_data, args) => {
                args.span_checked_completion((item_data, args).span(), index, cache)
            }
            Command::ItemDataName(item_data_name, args) => {
                args.span_checked_completion((item_data_name, args).span(), index, cache)
            }
            Command::ItemDataPrice(item_data_price, args) => {
                args.span_checked_completion((item_data_price, args).span(), index, cache)
            }
            Command::ItemDataDescription(item_data_description, args) => {
                args.span_checked_completion((item_data_description, args).span(), index, cache)
            }
            Command::ItemDataIcon(item_data_icon, args) => {
                args.span_checked_completion((item_data_icon, args).span(), index, cache)
            }
            Command::ItemDataMapIcon(item_data_map_icon, args) => {
                args.span_checked_completion((item_data_map_icon, args).span(), index, cache)
            }
            Command::NoRandomPlacement(no_random_placement, args) => {
                args.span_checked_completion((no_random_placement, args).span(), index, cache)
            }
            Command::RandomPlacementSlots(location, args) => {
                args.span_checked_completion((location, args).span(), index, cache)
            }
            Command::SetLogicState(_, _) => None,
            Command::OnlySimulation(only_simulation, args) => {
                args.span_checked_completion((only_simulation, args).span(), index, cache)
            }
            Command::Preplace(preplace, args) => {
                args.span_checked_completion((preplace, args).span(), index, cache)
            }
            Command::AreaOf(area_of, args) => {
                args.span_checked_completion((area_of, args).span(), index, cache)
            }
            Command::ItemOn(item_on, args) => {
                args.span_checked_completion((item_on, args).span(), index, cache)
            }
            Command::CountInArea(count_in_area, args) => {
                args.span_checked_completion((count_in_area, args).span(), index, cache)
            }
            Command::RandomBoolean(_, _) => None,
            Command::RandomInteger(random_integer, args) => {
                args.span_checked_completion((random_integer, args).span(), index, cache)
            }
            Command::RandomFloat(random_float, args) => {
                args.span_checked_completion((random_float, args).span(), index, cache)
            }
            Command::RandomPool(random_pool, args) => {
                args.span_checked_completion((random_pool, args).span(), index, cache)
            }
            Command::RandomFromPool(_, _) => None,
        }
    }
}

impl ErrCompletion for Command<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        // TODO typing ! doesn't give completions
        COMMAND_COMPLETION.clone()
    }
}

impl CompletionInSpan for AugmentFunArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.action.completion(index, cache)
    }
}

impl ErrCompletion for AugmentFunArgs<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![]
    }
}

impl CompletionInSpan for SpawnArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.x
            .completion(index, cache)
            .or_else(|| self.y.completion(index, cache))
    }
}

impl ErrCompletion for SpawnArgs<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Expression::err_completion(cache) // TODO offer spawn identifiers from paths.wotwl
    }
}

impl CompletionInSpan for TagsArg<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.0.completion(index, cache)
    }
}

impl ErrCompletion for TagsArg<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Expression::err_completion(cache)
    }
}

static GAME_DIFFICULTY_COMPLETION: LazyLock<Vec<CompletionItem>> =
    LazyLock::new(|| enum_member_completions(&GameDifficulty::VARIANTS));

impl CompletionInSpan for DifficultyVisibleArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.visible.completion(index, cache)
    }
}

impl ErrCompletion for DifficultyVisibleArgs<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        GAME_DIFFICULTY_COMPLETION.clone()
    }
}

impl CompletionInSpan for DifficultyLabelArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.label.completion(index, cache)
    }
}

impl ErrCompletion for DifficultyLabelArgs<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        GAME_DIFFICULTY_COMPLETION.clone()
    }
}

impl CompletionInSpan for DifficultyConfirmationArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.confirmation_message.completion(index, cache)
    }
}

impl ErrCompletion for DifficultyConfirmationArgs<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        GAME_DIFFICULTY_COMPLETION.clone()
    }
}

// TODO identifier completions in lots of places, just search for identifier in the ast...
impl Completion for ConfigBooleanArgs<'_> {
    fn completion(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.0.completion(index, cache)
    }
}

impl ErrCompletion for ConfigBooleanArgs<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![]
    }
}

impl Completion for ConfigIntegerArgs<'_> {
    fn completion(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.0.completion(index, cache)
    }
}

impl ErrCompletion for ConfigIntegerArgs<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![]
    }
}

impl Completion for ConfigIntegerRangeArgs<'_> {
    fn completion(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.0.completion(index, cache)
    }
}

impl ErrCompletion for ConfigIntegerRangeArgs<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![]
    }
}

impl Completion for ConfigFloatArgs<'_> {
    fn completion(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.0.completion(index, cache)
    }
}

impl ErrCompletion for ConfigFloatArgs<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![]
    }
}

impl Completion for ConfigFloatRangeArgs<'_> {
    fn completion(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.0.completion(index, cache)
    }
}

impl ErrCompletion for ConfigFloatRangeArgs<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![]
    }
}

impl CompletionInSpan for ConfigArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        config_literal_completion(&self.default, index, cache)
    }
}

impl CompletionInSpan for ConfigRangeArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        config_literal_completion(&self.default, index, cache)
            .or_else(|| config_literal_completion(&self.min, index, cache))
            .or_else(|| config_literal_completion(&self.max, index, cache))
    }
}

fn config_literal_completion(
    literal: &CommandArg<Spanned<Literal>>,
    index: usize,
    cache: &CacheValues,
) -> Option<Vec<CompletionItem>> {
    literal.value.as_option().and_then(|(_, literal)| {
        literal
            .value
            .as_option()
            .and_then(|literal| literal_completion(literal, index, cache))
    })
}

static CONFIG_TYPE_COMPLETION: LazyLock<Vec<CompletionItem>> =
    LazyLock::new(|| enum_member_completions(&ConfigType::VARIANTS));

impl Completion for ConfigType {
    fn completion(&self, _index: usize, _cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        None
    }
}

impl ErrCompletion for ConfigType {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        CONFIG_TYPE_COMPLETION.clone()
    }
}

impl Completion for SetConfigArgs<'_> {
    fn completion(&self, _index: usize, _cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        None
    }
}

impl ErrCompletion for SetConfigArgs<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![]
    }
}

impl CompletionInSpan for StateArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.ty.completion(index, cache)
    }
}

impl ErrCompletion for StateArgs<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![]
    }
}

static UBER_STATE_TYPE_COMPLETION: LazyLock<Vec<CompletionItem>> =
    LazyLock::new(|| enum_member_completions(&UberStateType::VARIANTS));

impl Completion for UberStateType {
    fn completion(&self, _index: usize, _cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        None
    }
}

impl ErrCompletion for UberStateType {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        UBER_STATE_TYPE_COMPLETION.clone()
    }
}

impl CompletionInSpan for LetArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.value.completion(index, cache)
    }
}

impl ErrCompletion for LetArgs<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![]
    }
}

impl CompletionInSpan for CommandIf<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.condition
            .completion(index, cache)
            .or_else(|| self.contents.completion(index, cache))
    }
}

impl ErrCompletion for CommandIf<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Expression::err_completion(cache)
    }
}

impl CompletionInSpan for CommandRepeat<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.amount
            .completion(index, cache)
            .or_else(|| self.contents.completion(index, cache))
    }
}

impl ErrCompletion for CommandRepeat<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Expression::err_completion(cache)
    }
}

impl CompletionInSpan for AddItemArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.0.completion(index, cache)
    }
}

impl ErrCompletion for AddItemArgs<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        ChangeItemPoolArgs::err_completion(cache)
    }
}

impl CompletionInSpan for RemoveItemArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.0.completion(index, cache)
    }
}

impl ErrCompletion for RemoveItemArgs<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        ChangeItemPoolArgs::err_completion(cache)
    }
}

impl CompletionInSpan for ChangeItemPoolArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.item
            .completion(index, cache)
            .or_else(|| self.amount.as_option()?.1.completion(index, cache))
    }
}

impl ErrCompletion for ChangeItemPoolArgs<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Action::err_completion(cache)
    }
}

impl CompletionInSpan for AddSpiritLightArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.0.completion(index, cache)
    }
}

impl ErrCompletion for AddSpiritLightArgs<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Expression::err_completion(cache)
    }
}

impl CompletionInSpan for RemoveSpiritLightArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.0.completion(index, cache)
    }
}

impl ErrCompletion for RemoveSpiritLightArgs<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Expression::err_completion(cache)
    }
}

impl CompletionInSpan for ItemDataArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.item
            .completion(index, cache)
            .or_else(|| self.name.completion(index, cache))
            .or_else(|| self.price.completion(index, cache))
            .or_else(|| self.description.completion(index, cache))
            .or_else(|| self.icon.completion(index, cache))
            .or_else(|| self.map_icon.completion(index, cache))
    }
}

impl ErrCompletion for ItemDataArgs<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Action::err_completion(cache)
    }
}

impl CompletionInSpan for ItemDataNameArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.item
            .completion(index, cache)
            .or_else(|| self.name.completion(index, cache))
    }
}

impl ErrCompletion for ItemDataNameArgs<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Action::err_completion(cache)
    }
}

impl CompletionInSpan for ItemDataPriceArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.item
            .completion(index, cache)
            .or_else(|| self.price.completion(index, cache))
    }
}

impl ErrCompletion for ItemDataPriceArgs<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Action::err_completion(cache)
    }
}

impl CompletionInSpan for ItemDataDescriptionArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.item
            .completion(index, cache)
            .or_else(|| self.description.completion(index, cache))
    }
}

impl ErrCompletion for ItemDataDescriptionArgs<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Action::err_completion(cache)
    }
}

impl CompletionInSpan for ItemDataIconArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.item
            .completion(index, cache)
            .or_else(|| self.icon.completion(index, cache))
    }
}

impl ErrCompletion for ItemDataIconArgs<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Action::err_completion(cache)
    }
}

impl CompletionInSpan for ItemDataMapIconArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.item
            .completion(index, cache)
            .or_else(|| self.map_icon.completion(index, cache))
    }
}

impl ErrCompletion for ItemDataMapIconArgs<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Action::err_completion(cache)
    }
}

impl CompletionInSpan for NoRandomPlacementArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.location.completion(index, cache)
    }
}

impl ErrCompletion for NoRandomPlacementArgs<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Expression::err_completion(cache)
    }
}

impl CompletionInSpan for RandomPlacementSlotsArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.location
            .completion(index, cache)
            .or_else(|| self.slots.completion(index, cache))
    }
}

impl ErrCompletion for RandomPlacementSlotsArgs<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Expression::err_completion(cache)
    }
}

impl CompletionInSpan for CommandOnlySimulation<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.0.completion(index, cache)
    }
}

impl Completion for EventBindingContent<'_> {
    fn completion(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        let (on, event_binding) = self;
        event_binding.span_checked_completion((on, event_binding).span(), index, cache)
    }
}

impl ErrCompletion for EventBindingContent<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![CompletionItem {
            label: "on".to_string(),
            ..Default::default()
        }]
    }
}

impl CompletionInSpan for PreplaceArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.item
            .completion(index, cache)
            .or_else(|| self.area.as_option()?.1.completion(index, cache))
    }
}

impl ErrCompletion for PreplaceArgs<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        Action::err_completion(cache)
    }
}

impl CompletionInSpan for AreaOfArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.item.completion(index, cache)
    }
}

impl ErrCompletion for AreaOfArgs<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![]
    }
}

impl CompletionInSpan for ItemOnArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.event.completion(index, cache)
    }
}

impl ErrCompletion for ItemOnArgs<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![]
    }
}

impl CompletionInSpan for CountInAreaArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.area_bindings
            .completion(index, cache)
            .or_else(|| self.items.completion(index, cache))
    }
}

impl ErrCompletion for CountInAreaArgs<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![]
    }
}

impl CompletionInSpan for CountInAreaBinding<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.area.completion(index, cache)
    }
}

impl ErrCompletion for CountInAreaBinding<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![]
    }
}

impl CompletionInSpan for RandomIntegerArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.0.completion(index, cache)
    }
}

impl ErrCompletion for RandomIntegerArgs<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        RandomNumberArgs::err_completion(cache)
    }
}

impl CompletionInSpan for RandomFloatArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.0.completion(index, cache)
    }
}

impl ErrCompletion for RandomFloatArgs<'_> {
    fn err_completion(cache: &CacheValues) -> Vec<CompletionItem> {
        RandomNumberArgs::err_completion(cache)
    }
}

impl CompletionInSpan for RandomNumberArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.min
            .completion(index, cache)
            .or_else(|| self.max.completion(index, cache))
    }
}

impl ErrCompletion for RandomNumberArgs<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![]
    }
}

impl CompletionInSpan for RandomPoolArgs<'_> {
    fn completion_in_span(&self, index: usize, cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        self.ty
            .completion(index, cache)
            .or_else(|| self.values.completion(index, cache))
    }
}

impl ErrCompletion for RandomPoolArgs<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        vec![]
    }
}

static TYPE_COMPLETION: LazyLock<Vec<CompletionItem>> =
    LazyLock::new(|| enum_member_completions(&Type::VARIANTS));

impl Completion for Type {
    fn completion(&self, _index: usize, _cache: &CacheValues) -> Option<Vec<CompletionItem>> {
        None
    }
}

impl ErrCompletion for Type {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        TYPE_COMPLETION.clone()
    }
}

static ANNOTATION_COMPLETION: LazyLock<Vec<CompletionItem>> =
    LazyLock::new(|| enum_member_completions(Annotation::VARIANTS));

impl CompletionInSpan for Annotation<'_> {
    fn completion_in_span(
        &self,
        _index: usize,
        _cache: &CacheValues,
    ) -> Option<Vec<CompletionItem>> {
        None
    }
}

impl ErrCompletion for Annotation<'_> {
    fn err_completion(_cache: &CacheValues) -> Vec<CompletionItem> {
        // TODO typing # doesn't give completions
        ANNOTATION_COMPLETION.clone()
    }
}
