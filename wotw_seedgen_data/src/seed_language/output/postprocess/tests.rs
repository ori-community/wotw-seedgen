use std::sync::LazyLock;

use rand_pcg::Pcg64Mcg;
use rustc_hash::FxHashMap;

use crate::{
    assets::TEST_ASSETS,
    seed_language::{
        compile::{clean_water, store_boolean},
        output::{
            postprocess::{count_in_area_message, postprocess},
            ClientTriggerEvents, CommandString, CommandVoid, CommandsOutput, Events,
            IntermediateOutput, ItemMetadata, PlaceholderMap, StringOrPlaceholder, UberStateEvent,
            UberStateEvents, UberStateTrigger,
        },
    },
    Area, UberIdentifier,
};

static MARSH_TRIGGER: LazyLock<UberStateTrigger> = LazyLock::new(|| {
    let uber_identifier = TEST_ASSETS
        .expect_pickups()
        .entries
        .iter()
        .find(|entry| entry.area == Area::Marsh && entry.value.is_none())
        .unwrap()
        .uber_identifier;

    UberStateTrigger::pickup_trigger(uber_identifier, None)
});

macro_rules! test {
    ($commands:expr, [$($placeholders:expr),+ $(,)?] $(,)?) => {
        let actual = test_postprocess($commands);
        let expected = vec![$(PlaceholderMap {
            strings: $placeholders,
        }),+];

        assert_eq!(actual, expected);
    };
}

#[test]
fn area_of() {
    for command in [clean_water(), test_call_function()] {
        let placeholder = StringOrPlaceholder::AreaOfPlaceholder(Box::new(command.clone()));

        test!(
            [test_output(vec![
                placeholder_event(placeholder.clone()),
                on_marsh(command.clone()),
            ])],
            [FxHashMap::from_iter([(
                placeholder.clone(),
                Area::Marsh.to_string().into()
            )])],
        );

        test!(
            [
                test_output(vec![
                    placeholder_event(placeholder.clone()),
                    on_multiworld(command),
                ]),
                test_output(vec![on_marsh_multiworld()]),
            ],
            [
                FxHashMap::from_iter([(
                    placeholder,
                    format!("<world>1</>'s {}", Area::Marsh).into()
                )]),
                FxHashMap::default(),
            ],
        );
    }
}

#[test]
fn item_on() {
    let placeholder = StringOrPlaceholder::ItemOnPlaceholder(Box::new(MARSH_TRIGGER.clone()));

    test!(
        [test_output(vec![
            placeholder_event(placeholder.clone()),
            on_marsh(clean_water()),
        ])],
        [FxHashMap::from_iter([(
            placeholder.clone(),
            clean_water().contained_messages().next().unwrap().clone(),
        )])],
    );

    // item_on currently utilizes the item messages generated during placement,
    // it has no actual multiworld awareness that could be tested here
}

#[test]
fn count_in_area() {
    for command in [clean_water(), test_call_function()] {
        let placeholder =
            StringOrPlaceholder::CountInAreaPlaceholder(vec![command.clone()], Area::Marsh);

        test!(
            [test_output(vec![
                placeholder_event(placeholder.clone()),
                on_marsh(command.clone()),
            ])],
            [FxHashMap::from_iter([(
                placeholder.clone(),
                count_in_area_message(
                    vec![(
                        &on_marsh(command.clone()),
                        TEST_ASSETS.expect_pickups().entries.first().unwrap(),
                    )],
                    &ItemMetadata::new(),
                )
            )])],
        );

        test!(
            [
                test_output(vec![
                    placeholder_event(placeholder.clone()),
                    on_marsh_multiworld(),
                ]),
                test_output(vec![on_multiworld(command)]),
            ],
            [
                FxHashMap::from_iter([(
                    placeholder,
                    count_in_area_message(
                        vec![(
                            &on_marsh_multiworld(),
                            TEST_ASSETS.expect_pickups().entries.first().unwrap(),
                        )],
                        &ItemMetadata::new(),
                    )
                )]),
                FxHashMap::default(),
            ],
        );
    }
}

fn test_postprocess<const N: usize>(commands: [CommandsOutput; N]) -> Vec<PlaceholderMap> {
    let mut output = commands.map(|commands| IntermediateOutput {
        commands,
        ..IntermediateOutput::default()
    });
    let mut output_iter_mut = output.iter_mut();
    let mut worlds = [(); N].map(|()| output_iter_mut.next().unwrap());

    postprocess(
        &mut worlds,
        TEST_ASSETS.expect_pickups(),
        &mut Pcg64Mcg::new(0),
    )
}

fn test_output(events: Vec<UberStateEvent>) -> CommandsOutput {
    CommandsOutput {
        events: Events {
            client: ClientTriggerEvents::default(),
            uber_state: UberStateEvents::from_vec_without_registering(events),
        },
        lookup: vec![CommandVoid::Multi {
            commands: Vec::new(),
        }],
    }
}

fn test_call_function() -> CommandVoid {
    CommandVoid::CallFunction {
        booleans: vec![],
        integers: vec![],
        floats: vec![],
        strings: vec![],
        index: 0,
    }
}

fn placeholder_event(placeholder: StringOrPlaceholder) -> UberStateEvent {
    UberStateEvent {
        trigger: UberStateTrigger::Binding(UberIdentifier::custom_boolean(0)),
        command: debug_log(placeholder),
    }
}

fn debug_log<S: Into<CommandString>>(message: S) -> CommandVoid {
    CommandVoid::DebugLog {
        message: message.into(),
    }
}

fn on_marsh(command: CommandVoid) -> UberStateEvent {
    UberStateEvent {
        trigger: MARSH_TRIGGER.clone(),
        command,
    }
}

fn on_multiworld(command: CommandVoid) -> UberStateEvent {
    UberStateEvent {
        trigger: UberStateTrigger::multiworld(0),
        command,
    }
}

fn on_marsh_multiworld() -> UberStateEvent {
    UberStateEvent {
        trigger: MARSH_TRIGGER.clone(),
        command: store_boolean(UberIdentifier::multiworld(0), true),
    }
}
