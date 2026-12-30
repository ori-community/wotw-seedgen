use std::{
    fmt::{self, Display},
    slice,
    sync::LazyLock,
};

use itertools::Itertools;
use rand_pcg::Pcg64Mcg;
use rustc_hash::FxHashMap;
use smallvec::smallvec;
use wotw_seedgen_data::{
    assets::TEST_ASSETS,
    logic_language::{
        ast::{Content, Paths},
        output::{Enemy, Graph, Requirement},
    },
    parse::SpannedOption,
    seed_language::{
        compile::{clean_water, energy_fragment, keystone, life_fragment, shard, skill},
        output::{
            CommandVoid, CommandsOutput, CommonItem, ContainedWrites, ContainedWritesExt,
            IntermediateOutput, ItemMetadata, UberStateEventBindings,
        },
        simulate::{Simulate, Simulation, UberStates},
    },
    test_logger, Difficulty,
    Shard::*,
    Skill::*,
    Teleporter, WorldSettings,
};

use crate::{
    item_pool::{ItemPool, ItemPoolBuilder},
    world::tests::test_world,
    World,
};

fn mock_world<'graph, 'settings>(
    graph: &'graph Graph,
    settings: &'settings WorldSettings,
    uber_states: UberStates,
) -> World<'graph, 'settings, 'graph, 'static> {
    let mut world = World::new(
        graph,
        0,
        settings,
        uber_states,
        &mut UberStateEventBindings::default(),
    );
    world.store_base_max_life(0, &CommandsOutput::NONE);
    world.store_base_max_energy(0., &CommandsOutput::NONE);
    world.store_shard_slots(0, &CommandsOutput::NONE);
    world.traverse_spawn(&CommandsOutput::NONE);
    world
}

fn find_test_solutions<'log>(
    world: &mut World<'_, '_, '_, 'log>,
    item_pool: &ItemPool<'log>,
    slots: usize,
) -> Vec<Vec<(CommandVoid, u32)>> {
    sorted_test_solutions(
        world
            .find_solutions_no_max_items(
                item_pool,
                i32::MAX,
                &IntermediateOutput::default(),
                slots,
                0,
                Some(u8::MAX),
            )
            .into_iter()
            .map(|solution| {
                amounts_from_item_list(
                    solution
                        .into_inner()
                        .0
                        .into_iter()
                        .map(|item| (*item_pool[item]).clone()),
                )
            })
            .collect(),
    )
}

fn amounts_from_item_list<I>(items: I) -> Vec<(CommandVoid, u32)>
where
    I: IntoIterator<Item = CommandVoid>,
{
    let mut map = FxHashMap::default();

    for item in items {
        *map.entry(item).or_default() += 1;
    }

    map.into_iter().collect()
}

fn sorted_test_solutions(
    mut solutions: Vec<Vec<(CommandVoid, u32)>>,
) -> Vec<Vec<(CommandVoid, u32)>> {
    sort_test_solutions(&mut solutions);
    solutions
}

fn sort_test_solutions(solutions: &mut Vec<Vec<(CommandVoid, u32)>>) {
    for solution in &mut *solutions {
        solution.sort_by_cached_key(solution_sort_key);
    }

    solutions
        .sort_by_cached_key(|solution| solution.iter().map(solution_sort_key).collect::<Vec<_>>());
}

fn solution_sort_key((item, amount): &(CommandVoid, u32)) -> (CommonItem, u32) {
    (
        item.direct_contained_uber_state_writes(&[])
            .common_items()
            .next()
            .unwrap(),
        *amount,
    )
}

fn display_test_solutions(solutions: &[Vec<(CommandVoid, u32)>]) -> DisplayTestSolutions<'_> {
    DisplayTestSolutions { solutions }
}

struct DisplayTestSolutions<'a> {
    solutions: &'a [Vec<(CommandVoid, u32)>],
}

impl Display for DisplayTestSolutions<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{solutions}]",
            solutions = self
                .solutions
                .iter()
                .format_with(", ", |items, f| f(&format_args!(
                    "[{items}]",
                    items = items
                        .iter()
                        .format_with(", ", |(item, amount), f| f(&format_args!(
                            "({item}, {amount})",
                            item = ItemMetadata::default()
                                .get(item)
                                .log_name(&CommandsOutput::NONE)
                        )))
                )))
        )
    }
}

macro_rules! make_test_solutions {
    (@items [($item:expr, $amount:expr), $($more:tt)*] [$($done:tt)*]) => {
        make_test_solutions!(@items [$($more)*] [($item, $amount), $($done)*])
    };

    (@items [$item:expr, $($more:tt)*] [$($done:tt)*]) => {
        make_test_solutions!(@items [$($more)*] [($item, 1), $($done)*])
    };

    (@items [($item:expr, $amount:expr)] [$($done:tt)*]) => {
        FxHashMap::from_iter([($item, $amount), $($done)*]).into_iter().collect()
    };

    (@items [$item:expr] [$($done:tt)*]) => {
        FxHashMap::from_iter([($item, 1), $($done)*]).into_iter().collect()
    };

    ([$([$($items:tt)*]),* $(,)?]) => {
        sorted_test_solutions(vec![$(make_test_solutions!(@items [$($items)*] [])),*])
    };
}

macro_rules! assert_eq_solutions {
    ($solutions:expr, $expected:expr $(,)?) => {{
        let solutions = $solutions;
        let expected = $expected;

        if solutions != expected {
            panic!(
                "`solutions != expected`\n  solutions: {solutions}\n  expected:  {expected}",
                solutions = display_test_solutions(&solutions),
                expected = display_test_solutions(&expected),
            );
        }
    }};
}

#[test]
fn mock_solutions() {
    test_logger();

    let mut settings = WorldSettings::default();

    let mut item_pool = ItemPoolBuilder::new(
        &mut Pcg64Mcg::new(0xcafef00dd15ea5e5),
        &CommandsOutput::NONE,
    );
    item_pool.add_amount(life_fragment(), 99, &CommandsOutput::NONE);
    item_pool.add_amount(energy_fragment(), 99, &CommandsOutput::NONE);
    item_pool.remove(&shard(Energy), &IntermediateOutput::default());
    item_pool.remove(&shard(Vitality), &IntermediateOutput::default());
    let item_pool = item_pool.finish();

    macro_rules! test {
        (@graph $requirement:expr) => {{
            let requirement = $requirement;
            eprintln!("testing {requirement}");
            TEST_ASSETS.test_graph(requirement)
        }};

        (@test_solutions $world:expr, [$([$($items:tt)*]),* $(,)?]) => {
            assert_eq_solutions!(
                find_test_solutions(&mut $world, &item_pool, usize::MAX),
                make_test_solutions!([$([$($items)*]),*])
            );
        };

        (spawn with [$($items:tt)*], $requirement:expr, $($more:tt)*) => {
            let graph = test!(@graph $requirement);
            let mut world = mock_world(&graph, &settings, TEST_ASSETS.uber_states.clone());

            for item in [$($items)*] {
                item.simulate(&mut world, &CommandsOutput::NONE);
            }

            test!(@test_solutions world, $($more)*);
        };

        ($requirement:expr, $($more:tt)*) => {{
            let graph = test!(@graph $requirement);
            let mut world = mock_world(&graph, &settings, TEST_ASSETS.uber_states.clone());

            test!(@test_solutions world, $($more)*);
        }};
    }

    test!(Requirement::Impossible, []);

    test!(Requirement::Skill(Shuriken), [[skill(Shuriken)]]);

    test!(
        Requirement::Or(vec![
            Requirement::Skill(Sword),
            Requirement::Skill(Shuriken)
        ]),
        [[skill(Sword)], [skill(Shuriken)]]
    );

    test!(
        Requirement::And(vec![
            Requirement::Skill(Sword),
            Requirement::Skill(Shuriken)
        ]),
        [[skill(Sword), skill(Shuriken)]]
    );

    test!(
        Requirement::EnergySkill(Grenade, 2.),
        [[skill(Grenade), (energy_fragment(), 8)]]
    );

    test!(Requirement::Damage(36.), [[(life_fragment(), 8)]]);

    test!(
        Requirement::And(vec![Requirement::Damage(18.), Requirement::Damage(18.)]),
        [
            [(life_fragment(), 8)],
            [
                (life_fragment(), 4),
                (energy_fragment(), 4),
                skill(Regenerate)
            ]
        ]
    );

    test!(
        Requirement::Or(vec![Requirement::Damage(36.), Requirement::Damage(18.)]),
        [[(life_fragment(), 4)]]
    );

    test!(
        Requirement::BreakWall(12.),
        [
            [skill(Sword)],
            [skill(Hammer)],
            [skill(Bow), (energy_fragment(), 3)],
            [skill(Grenade), (energy_fragment(), 4)],
            [skill(Shuriken), (energy_fragment(), 4)],
            [skill(Blaze), (energy_fragment(), 4)],
            [skill(Spear), (energy_fragment(), 8)],
        ]
    );

    test!(
        Requirement::Combat(smallvec![(Enemy::Slug, 1)]),
        [
            [skill(Sword)],
            [skill(Hammer)],
            [skill(Bow), (energy_fragment(), 4)],
            [skill(Grenade), (energy_fragment(), 4)],
            [skill(Shuriken), (energy_fragment(), 4)],
            [skill(Blaze), (energy_fragment(), 4)],
            [skill(Flash), (energy_fragment(), 8)],
            [skill(Spear), (energy_fragment(), 8)],
        ]
    );

    test!(
        spawn with [skill(Launch)],
        Requirement::Combat(smallvec![
            (Enemy::Skeeto, 2),
            (Enemy::EnergyRefill, 2),
            (Enemy::Mantis, 1),
            (Enemy::SmallSkeeto, 4),
            (Enemy::EnergyRefill, 2),
            (Enemy::Mantis, 1),
            (Enemy::Skeeto, 1)
        ]),
        [
            [skill(Sword)],
            [skill(Hammer)],
            [skill(Bow), (energy_fragment(), 31)],
            [skill(Grenade), (energy_fragment(), 56)],
            [skill(Shuriken), (energy_fragment(), 46)],
            [skill(Blaze), (energy_fragment(), 56)],
            [skill(Flash), (energy_fragment(), 56)],
            [skill(Spear), (energy_fragment(), 80)],
        ]
    );

    settings.difficulty = Difficulty::Unsafe;

    test!(
        Requirement::And(vec![
            Requirement::Damage(18.),
            Requirement::Damage(18.),
            Requirement::Damage(18.),
        ]),
        [
            [(life_fragment(), 11)],
            [shard(Resilience), (life_fragment(), 10)],
            [
                skill(Regenerate),
                (life_fragment(), 8),
                (energy_fragment(), 2)
            ],
            [
                skill(Regenerate),
                (life_fragment(), 4),
                (energy_fragment(), 4)
            ],
            [
                skill(Regenerate),
                shard(Resilience),
                (life_fragment(), 7),
                (energy_fragment(), 2)
            ],
            [
                skill(Regenerate),
                shard(Overcharge),
                (life_fragment(), 4),
                (energy_fragment(), 3)
            ],
        ]
    );

    test!(
        spawn with [skill(Bow)],
        Requirement::BreakWall(12.),
        [
           [skill(Sword)],
           [skill(Hammer)],
            [(energy_fragment(), 2)],
            [
                shard(Overcharge),
                (energy_fragment(), 1)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 1),
                (life_fragment(), 1)
            ],
            [
                shard(LifePact),
                (life_fragment(), 2)
            ],
            [
                shard(LifePact),
                shard(Overcharge),
                (life_fragment(), 1)
            ],
        ]
    );

    test!(
        Requirement::BreakWall(12.),
        [
            [skill(Sword)],
            [skill(Hammer)],
            [skill(Bow), (energy_fragment(), 2)],
            [skill(Bow), shard(Overcharge), energy_fragment()],
            [
                skill(Bow),
                shard(LifePact),
                energy_fragment(),
                life_fragment()
            ],
            [skill(Bow), shard(LifePact), (life_fragment(), 2)],
            [
                skill(Bow),
                shard(LifePact),
                shard(Overcharge),
                life_fragment()
            ],
            [skill(Grenade), (energy_fragment(), 2)],
            [skill(Grenade), shard(Overcharge), energy_fragment()],
            [
                skill(Grenade),
                shard(LifePact),
                energy_fragment(),
                (life_fragment(), 2)
            ],
            [skill(Grenade), shard(LifePact), (life_fragment(), 3)],
            [
                skill(Grenade),
                shard(LifePact),
                shard(Overcharge),
                (life_fragment(), 2)
            ],
            [skill(Shuriken), (energy_fragment(), 2)],
            [skill(Shuriken), shard(Overcharge), energy_fragment()],
            [
                skill(Shuriken),
                shard(LifePact),
                energy_fragment(),
                (life_fragment(), 2)
            ],
            [skill(Shuriken), shard(LifePact), (life_fragment(), 3)],
            [
                skill(Shuriken),
                shard(LifePact),
                shard(Overcharge),
                (life_fragment(), 2)
            ],
            [skill(Blaze), (energy_fragment(), 2)],
            [skill(Blaze), shard(Overcharge), energy_fragment()],
            [
                skill(Blaze),
                shard(LifePact),
                energy_fragment(),
                (life_fragment(), 2)
            ],
            [skill(Blaze), shard(LifePact), (life_fragment(), 3)],
            [
                skill(Blaze),
                shard(LifePact),
                shard(Overcharge),
                (life_fragment(), 2)
            ],
            [skill(Spear), (energy_fragment(), 4)],
            [skill(Spear), shard(Overcharge), (energy_fragment(), 2)],
            [
                skill(Spear),
                shard(LifePact),
                (energy_fragment(), 3),
                (life_fragment(), 2)
            ],
            [
                skill(Spear),
                shard(LifePact),
                (energy_fragment(), 2),
                (life_fragment(), 3)
            ],
            [
                skill(Spear),
                shard(LifePact),
                energy_fragment(),
                (life_fragment(), 4)
            ],
            [skill(Spear), shard(LifePact), (life_fragment(), 5)],
            [
                skill(Spear),
                shard(LifePact),
                shard(Overcharge),
                energy_fragment(),
                (life_fragment(), 2)
            ],
            [
                skill(Spear),
                shard(LifePact),
                shard(Overcharge),
                (life_fragment(), 3)
            ],
            [skill(Sentry), (energy_fragment(), 4)],
            [skill(Sentry), shard(Overcharge), (energy_fragment(), 2)],
            [
                skill(Sentry),
                shard(LifePact),
                (energy_fragment(), 3),
                (life_fragment(), 2)
            ],
            [
                skill(Sentry),
                shard(LifePact),
                (energy_fragment(), 2),
                (life_fragment(), 3)
            ],
            [
                skill(Sentry),
                shard(LifePact),
                energy_fragment(),
                (life_fragment(), 4)
            ],
            [skill(Sentry), shard(LifePact), (life_fragment(), 5)],
            [
                skill(Sentry),
                shard(LifePact),
                shard(Overcharge),
                energy_fragment(),
                (life_fragment(), 2)
            ],
            [
                skill(Sentry),
                shard(LifePact),
                shard(Overcharge),
                (life_fragment(), 3)
            ],
        ]
    );

    test!(
        // TODO this should really be equivalent to Requirement::EnergySkill(Grenade, 2.0)
        Requirement::And(vec![
            Requirement::EnergySkill(Grenade, 1.),
            Requirement::EnergySkill(Grenade, 1.)
        ]),
        [
            [skill(Grenade), (energy_fragment(), 4)],
            [skill(Grenade), shard(Overcharge), (energy_fragment(), 2)],
            [
                skill(Grenade),
                shard(LifePact),
                (energy_fragment(), 3),
                (life_fragment(), 2)
            ],
            [
                skill(Grenade),
                shard(LifePact),
                (energy_fragment(), 2),
                (life_fragment(), 3)
            ],
            [
                skill(Grenade),
                shard(LifePact),
                energy_fragment(),
                (life_fragment(), 4)
            ],
            [skill(Grenade), shard(LifePact), (life_fragment(), 5)],
            [
                skill(Grenade),
                shard(LifePact),
                shard(Overcharge),
                energy_fragment(),
                (life_fragment(), 2)
            ],
            [
                skill(Grenade),
                shard(LifePact),
                shard(Overcharge),
                (life_fragment(), 3)
            ],
            [
                skill(Grenade),
                shard(LifePact),
                shard(Resilience),
                energy_fragment(),
                (life_fragment(), 3)
            ],
            [
                skill(Grenade),
                shard(LifePact),
                shard(Resilience),
                (life_fragment(), 4)
            ],
            [
                skill(Grenade),
                shard(LifePact),
                shard(Overcharge),
                shard(Resilience),
                (life_fragment(), 2)
            ],
        ]
    );

    // TODO damage upgrades as destroy solution?

    test!(
        // TODO Launch can kill enemies though?
        spawn with [skill(Bow), skill(Grenade), skill(Launch)],
        Requirement::Combat(smallvec![
            (Enemy::Hornbug, 1),
            (Enemy::Bat, 1),
            (Enemy::Sandworm, 2),
            (Enemy::Lizard, 2),
            (Enemy::Skeeto, 3),
            (Enemy::SneezeSlug, 1)
        ]),
        [
            [skill(Sword)],
            [skill(Hammer)],
            [(energy_fragment(), 32)],
            [shard(Overcharge), (energy_fragment(), 16)],
            [
                shard(LifePact),
                (energy_fragment(), 31),
                (life_fragment(), 1)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 30),
                (life_fragment(), 2)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 29),
                (life_fragment(), 3)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 28),
                (life_fragment(), 4)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 27),
                (life_fragment(), 5)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 26),
                (life_fragment(), 6)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 25),
                (life_fragment(), 7)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 24),
                (life_fragment(), 8)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 23),
                (life_fragment(), 9)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 22),
                (life_fragment(), 10)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 21),
                (life_fragment(), 11)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 20),
                (life_fragment(), 12)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 19),
                (life_fragment(), 13)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 18),
                (life_fragment(), 14)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 17),
                (life_fragment(), 15)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 16),
                (life_fragment(), 16)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 15),
                (life_fragment(), 17)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 14),
                (life_fragment(), 18)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 13),
                (life_fragment(), 19)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 12),
                (life_fragment(), 20)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 11),
                (life_fragment(), 21)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 10),
                (life_fragment(), 22)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 9),
                (life_fragment(), 23)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 8),
                (life_fragment(), 24)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 7),
                (life_fragment(), 25)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 6),
                (life_fragment(), 26)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 5),
                (life_fragment(), 27)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 4),
                (life_fragment(), 28)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 3),
                (life_fragment(), 29)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 2),
                (life_fragment(), 30)
            ],
            [
                shard(LifePact),
                (energy_fragment(), 1),
                (life_fragment(), 31)
            ],
            [
                shard(LifePact),
                (life_fragment(), 32)
            ],
            [
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 15),
                (life_fragment(), 1)
            ],
            [
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 14),
                (life_fragment(), 2)
            ],
            [
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 13),
                (life_fragment(), 3)
            ],
            [
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 12),
                (life_fragment(), 4)
            ],
            [
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 11),
                (life_fragment(), 5)
            ],
            [
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 10),
                (life_fragment(), 6)
            ],
            [
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 9),
                (life_fragment(), 7)
            ],
            [
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 8),
                (life_fragment(), 8)
            ],
            [
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 7),
                (life_fragment(), 9)
            ],
            [
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 6),
                (life_fragment(), 10)
            ],
            [
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 5),
                (life_fragment(), 11)
            ],
            [
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 4),
                (life_fragment(), 12)
            ],
            [
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 3),
                (life_fragment(), 13)
            ],
            [
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 2),
                (life_fragment(), 14)
            ],
            [
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 1),
                (life_fragment(), 15)
            ],
            [
                shard(LifePact),
                shard(Overcharge),
                (life_fragment(), 16)
            ],
            [
                skill(Burrow),
                (energy_fragment(), 27)
            ],
            [
                skill(Burrow),
                shard(Overcharge),
                (energy_fragment(), 14)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 26),
                (life_fragment(), 1)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 25),
                (life_fragment(), 2)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 24),
                (life_fragment(), 3)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 23),
                (life_fragment(), 4)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 22),
                (life_fragment(), 5)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 21),
                (life_fragment(), 6)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 20),
                (life_fragment(), 7)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 19),
                (life_fragment(), 8)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 18),
                (life_fragment(), 9)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 17),
                (life_fragment(), 10)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 16),
                (life_fragment(), 11)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 15),
                (life_fragment(), 12)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 14),
                (life_fragment(), 13)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 13),
                (life_fragment(), 14)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 12),
                (life_fragment(), 15)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 11),
                (life_fragment(), 16)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 10),
                (life_fragment(), 17)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 9),
                (life_fragment(), 18)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 8),
                (life_fragment(), 19)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 7),
                (life_fragment(), 20)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 6),
                (life_fragment(), 21)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 5),
                (life_fragment(), 22)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 4),
                (life_fragment(), 23)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 3),
                (life_fragment(), 24)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 2),
                (life_fragment(), 25)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (energy_fragment(), 1),
                (life_fragment(), 26)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                (life_fragment(), 27)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 13),
                (life_fragment(), 1)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 12),
                (life_fragment(), 2)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 11),
                (life_fragment(), 3)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 10),
                (life_fragment(), 4)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 9),
                (life_fragment(), 5)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 8),
                (life_fragment(), 6)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 7),
                (life_fragment(), 7)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 6),
                (life_fragment(), 8)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 5),
                (life_fragment(), 9)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 4),
                (life_fragment(), 10)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 3),
                (life_fragment(), 11)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 2),
                (life_fragment(), 12)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                shard(Overcharge),
                (energy_fragment(), 1),
                (life_fragment(), 13)
            ],
            [
                skill(Burrow),
                shard(LifePact),
                shard(Overcharge),
                (life_fragment(), 14)
            ],
        ]
    );
}

// useful helpers when writing the expected spawn solutions

// const DPES: [(Skill, f32); 7] = [
//     (Bow, Bow.damage_per_energy(false)),
//     (Shuriken, Shuriken.damage_per_energy(false)),
//     (Blaze, Blaze.damage_per_energy(false)),
//     (Grenade, Grenade.damage_per_energy(false)),
//     (Flash, Flash.damage_per_energy(false)),
//     (Spear, Spear.damage_per_energy(false)),
//     (Sentry, Sentry.damage_per_energy(false)),
// ];

// const fn cost_to_destroy(skill: Skill, life: f32) -> f32 {
//     (life / skill.total_damage(false)).ceil() * 2. * skill.energy_cost()
// }

// const fn costs_to_destroy(life: f32) -> [(Skill, f32); 7] {
//     [
//         (Bow, cost_to_destroy(Bow, life)),
//         (Shuriken, cost_to_destroy(Shuriken, life)),
//         (Blaze, cost_to_destroy(Blaze, life)),
//         (Grenade, cost_to_destroy(Grenade, life)),
//         (Flash, cost_to_destroy(Flash, life)),
//         (Spear, cost_to_destroy(Spear, life)),
//         (Sentry, cost_to_destroy(Sentry, life)),
//     ]
// }

// const fn costs_to_defeat(enemy: Enemy) -> [(Skill, f32); 7] {
//     costs_to_destroy(enemy.life())
// }

static GORLEK_SETTINGS: LazyLock<WorldSettings> =
    LazyLock::new(|| WorldSettings::difficulty_default(Difficulty::Gorlek));

static REGIONLESS_GRAPH: LazyLock<Graph> = LazyLock::new(|| {
    let source = TEST_ASSETS.expect_paths();

    let mut paths = Paths::parse(&source.content).eprint_errors(source).unwrap();

    paths
        .contents
        .more
        .retain(|(_, content)| !matches!(content.value, SpannedOption::Some(Content::Region(..))));

    Graph::compiler()
        .with_settings(slice::from_ref(&*GORLEK_SETTINGS))
        .compile(
            paths,
            TEST_ASSETS.expect_pickups().clone(),
            TEST_ASSETS.expect_states().clone(),
        )
        .eprint_errors(source)
        .unwrap()
});

static ITEM_POOL: LazyLock<ItemPool> = LazyLock::new(|| {
    let mut builder = ItemPoolBuilder::new(&mut Pcg64Mcg::new(0), &CommandsOutput::NONE);
    // for simplicity
    builder.remove(&shard(Vitality), &IntermediateOutput::default());
    builder.remove(&shard(Resilience), &IntermediateOutput::default());
    builder.remove(&shard(Energy), &IntermediateOutput::default());
    builder.finish()
});

fn spawn_solutions_prelude(spawn: &str) -> World<'static, 'static, 'static, 'static> {
    let graph = &*REGIONLESS_GRAPH;
    test_logger();

    let mut world = test_world(graph, &GORLEK_SETTINGS, spawn);
    world.traverse_spawn(&CommandsOutput::NONE);

    world
}

#[test]
fn marsh_spawn_solutions() {
    let mut world = spawn_solutions_prelude("MarshSpawn.Main");

    assert_eq_solutions!(
        find_test_solutions(&mut world, &ITEM_POOL, 7),
        make_test_solutions!([
            // Marsh.CollapsingLog.HiddenSL
            [skill(DoubleJump)],
            [skill(Dash)],
            [skill(Glide)],
            [skill(Launch)],
            [skill(Sword)],
            [skill(Hammer)],
            // Marsh.LongSwimSL
            [clean_water()],
            // Marsh.CollapsingLog.BashEF
            [skill(Bash)],
            // Marsh.CollapsingLog.Shard
            [skill(Bow)],
            [skill(Shuriken)],
            [skill(Blaze), (energy_fragment(), 2)],
            [skill(Grenade), (energy_fragment(), 2)],
            [skill(Spear), (energy_fragment(), 2)],
            // TODO should sentry be allowed? [skill(Sentry), (energy_fragment(), 2)],
            // Marsh.RegenerateTree
            [(keystone(), 2)]
        ]),
    );
}

#[test]
fn den_spawn_solutions() {
    let mut world = spawn_solutions_prelude("HowlsDen.Teleporter");

    assert_eq_solutions!(
        find_test_solutions(&mut world, &ITEM_POOL, 7),
        make_test_solutions!([
            // Marsh.Den.LaserKS
            [skill(DoubleJump)],
            [skill(Bash), skill(Grenade)],
            [skill(Launch)],
            // Marsh.DoubleJumpTree
            [skill(Dash), skill(Glide)],
            [skill(Hammer)],
            // Marsh.Den.AboveTPSL
            [skill(Bash), skill(Sword)],
            [skill(Bash), skill(Bow)],
            [skill(Bash), skill(Shuriken)],
            [skill(Bash), skill(Blaze)],
            [skill(Bash), skill(Spear), (energy_fragment(), 2)],
        ]),
    );
}

#[test]
fn hollow_spawn_solutions() {
    let mut world = spawn_solutions_prelude("EastHollow.Teleporter");

    assert_eq_solutions!(
        find_test_solutions(&mut world, &ITEM_POOL, 7),
        make_test_solutions!([
            // Hollow.BashTree via EastHollow.VoiceDoorPlatform
            [skill(Launch)],
            [skill(Bash), skill(DoubleJump)],
            [skill(Bash), skill(Dash)],
            [skill(Bash), skill(Glide)],
            [skill(Bash), skill(Sword)],
            // Hollow.BashTree via EastHollow.BeetleFight
            [
                skill(Regenerate),
                (life_fragment(), 2),
                skill(Sword),
                skill(DoubleJump)
            ],
            [
                skill(Regenerate),
                (life_fragment(), 2),
                skill(Sword),
                skill(Dash)
            ],
            [
                skill(Regenerate),
                (life_fragment(), 2),
                skill(Hammer),
                skill(DoubleJump)
            ],
            [
                skill(Regenerate),
                (life_fragment(), 2),
                skill(Hammer),
                skill(Dash)
            ],
            // Hollow.Hornbug.CeilingSL
            [skill(Bash), skill(Hammer), skill(Grenade)],
        ]),
    );
}

#[test]
fn glades_spawn_solutions() {
    let mut world = spawn_solutions_prelude("GladesTown.Teleporter");

    assert_eq_solutions!(
        find_test_solutions(&mut world, &ITEM_POOL, 7),
        make_test_solutions!([
            // Glades.LupoHome.PotSL
            [clean_water()],
            [skill(Burrow)],
            // Glades.Twillen.BreakFloorOre
            [skill(Hammer)],
            [skill(Spear), (energy_fragment(), 2)],
            // Glades.CoalUpdraft.CeilingSL
            [skill(Launch)],
            [skill(Flap), skill(Glide)],
            [skill(DoubleJump), shard(TripleJump)],
            // anchor WestGlades.RightLowerPool
            // [skill(DoubleJump), skill(Bash)],
            // [skill(Bash), skill(Grenade), skill(Dash)],
            // [skill(Bash), skill(Grenade), skill(Glide)],
            // [skill(Bash), skill(Grenade), skill(Sword)],
            // [skill(DoubleJump), skill(Dash), skill(Sword)],
            // [skill(DoubleJump), skill(Dash), skill(Glide), skill(Bow)],
            // [skill(DoubleJump), skill(Dash), skill(Glide), skill(Shuriken), (energy_fragment(), 2)],
            // [skill(DoubleJump), skill(Dash), skill(Glide), skill(Blaze), (energy_fragment(), 2)],
            // [skill(DoubleJump), skill(Dash), skill(Glide), skill(Grenade), (energy_fragment(), 2)],
            // [skill(DoubleJump), skill(Dash), skill(Glide), skill(Flash), (energy_fragment(), 2)],
            // Glades.LowerLake.CeilingSL
            [skill(DoubleJump), skill(Bash)],
            [skill(Bash), skill(Grenade), skill(Dash)],
            [
                skill(Bash),
                skill(Grenade),
                skill(Glide),
                (energy_fragment(), 2)
            ],
            [
                skill(Bash),
                skill(Grenade),
                skill(Sword),
                (energy_fragment(), 2)
            ],
            [skill(Bash), skill(Grenade), skill(Glide), skill(Bow)],
            [skill(Bash), skill(Grenade), skill(Glide), skill(WaterDash)],
            [skill(Bash), skill(Grenade), skill(Sword), skill(WaterDash)],
            // Glades.LowerLake.GrappleSL
            [skill(Grapple), skill(Bash), skill(Grenade), skill(Glide)],
            [skill(Grapple), skill(Bash), skill(Grenade), skill(Sword)],
            [skill(Grapple), skill(DoubleJump), skill(Dash), skill(Sword)],
            [
                skill(Grapple),
                skill(DoubleJump),
                skill(Dash),
                skill(Glide),
                skill(Bow)
            ],
            [
                skill(Grapple),
                skill(DoubleJump),
                skill(Dash),
                skill(Glide),
                skill(Shuriken),
                (energy_fragment(), 2)
            ],
            [
                skill(Grapple),
                skill(DoubleJump),
                skill(Dash),
                skill(Glide),
                skill(Blaze),
                (energy_fragment(), 2)
            ],
            [
                skill(Grapple),
                skill(DoubleJump),
                skill(Dash),
                skill(Glide),
                skill(Grenade),
                (energy_fragment(), 2)
            ],
            [
                skill(Grapple),
                skill(DoubleJump),
                skill(Dash),
                skill(Glide),
                skill(Flash),
                (energy_fragment(), 2)
            ],
        ]),
    );
}

#[test]
fn wellspring_spawn_solutions() {
    let mut world = spawn_solutions_prelude("InnerWellspring.Teleporter");

    assert_eq_solutions!(
        find_test_solutions(&mut world, &ITEM_POOL, 7),
        make_test_solutions!([
            // Wellspring.ThirdFloor.SwimOre
            [clean_water()],
            // Wellspring.OutsideRight.Ore
            [skill(DoubleJump)],
            [skill(Dash)],
            [skill(Glide)],
            [skill(Sword)],
            [skill(Hammer)],
            [skill(Grapple)],
            [skill(Launch)],
            [skill(Bash), skill(Grenade)],
        ]),
    );
}

#[test]
fn woods_entrance_spawn_solutions() {
    let mut world = spawn_solutions_prelude("WoodsEntry.Teleporter");

    assert_eq_solutions!(
        find_test_solutions(&mut world, &ITEM_POOL, 7),
        make_test_solutions!([
            // Woods.Entrance.LeafPileSL
            [skill(Flap)],
            // Woods.Entrance.AboveSwampSL
            [skill(DoubleJump)],
            [skill(Dash)],
            [skill(Glide)],
            [skill(Launch)],
            [skill(Bash), skill(Grenade)],
            // Hollow.Wisp
            [clean_water(), skill(Bash)],
            // Woods.FirstDoor.LowerKS
            [skill(Sword), skill(Bow)],
            [skill(Sword), skill(Shuriken)],
            [skill(Sword), skill(Grenade), (energy_fragment(), 2)],
            // [skill(Sword), skill(Sentry), (energy_fragment(), 2)],
            [skill(Hammer), skill(Bow)],
            [skill(Hammer), skill(Shuriken)],
            [skill(Hammer), skill(Grenade), (energy_fragment(), 2)],
            // [skill(Hammer), skill(Sentry), (energy_fragment(), 2)],
        ]),
    );
}

#[test]
fn woods_exit_spawn_solutions() {
    let mut world = spawn_solutions_prelude("WoodsMain.Teleporter");

    assert_eq_solutions!(
        find_test_solutions(&mut world, &ITEM_POOL, 7),
        make_test_solutions!([
            // Woods.Shrine.SL
            [skill(Glide)],
            [skill(Launch)],
            // Woods.ExitTP.Corruption + Combat=2xBalloon
            // [skill(Sword), skill(Bow)],
            // [skill(Sword), skill(Shuriken)],
            // [skill(Hammer), skill(Bow)],
            // [skill(Hammer), skill(Shuriken)],
            // [skill(Grenade), skill(Bow)],
            // [skill(Grenade), skill(Shuriken)],
            // [skill(Grenade), (energy_fragment(), 2)],
            // [skill(Blaze), skill(Bow)],
            // [skill(Blaze), skill(Shuriken)],
            // [skill(Sentry), skill(Bow)],
            // [skill(Sentry), skill(Shuriken)],
            // Woods.CollapsingOwl.SL
            [skill(DoubleJump), skill(Sword), skill(Bow)],
            [skill(DoubleJump), skill(Sword), skill(Shuriken)],
            [skill(DoubleJump), skill(Hammer), skill(Bow)],
            [skill(DoubleJump), skill(Hammer), skill(Shuriken)],
            [
                skill(DoubleJump),
                skill(Sword),
                skill(Grenade),
                (energy_fragment(), 2)
            ],
            [
                skill(DoubleJump),
                skill(Hammer),
                skill(Grenade),
                (energy_fragment(), 2)
            ],
            [
                skill(DoubleJump),
                shard(TripleJump),
                skill(Grenade),
                skill(Bow)
            ],
            [
                skill(DoubleJump),
                shard(TripleJump),
                skill(Grenade),
                skill(Shuriken)
            ],
            [
                skill(DoubleJump),
                shard(TripleJump),
                skill(Grenade),
                (energy_fragment(), 2)
            ],
            [
                skill(DoubleJump),
                shard(TripleJump),
                skill(Blaze),
                skill(Bow)
            ],
            [
                skill(DoubleJump),
                shard(TripleJump),
                skill(Blaze),
                skill(Shuriken)
            ],
            [
                skill(DoubleJump),
                shard(TripleJump),
                skill(Sentry),
                skill(Bow)
            ],
            [
                skill(DoubleJump),
                shard(TripleJump),
                skill(Sentry),
                skill(Shuriken)
            ],
            [skill(Bash), skill(Grenade), skill(Dash)],
            [skill(Bash), skill(Grenade), skill(Bow)],
            [
                skill(Bash),
                skill(Grenade),
                skill(Shuriken),
                (energy_fragment(), 2)
            ],
        ]),
    );
}

#[test]
fn reach_spawn_solutions() {
    let mut world = spawn_solutions_prelude("LowerReach.Teleporter");
    world.store_skill(Grenade, true, &CommandsOutput::NONE);

    assert_eq_solutions!(
        find_test_solutions(&mut world, &ITEM_POOL, 7),
        make_test_solutions!([
            // TODO this is incorrect in paths.wotwl, the ice wall next to the teleporter should be a state
            // if this was correct, Reach.JuggleSoup.MeltIceSL would be reachable on spawn and not considered here
            // some solution below are commented out because they become redundant as a consequence
            // Reach.JuggleSoup.MeltIceSL
            [(energy_fragment(), 2)],
            [skill(Sword)],
            [skill(Bow)],
            [skill(Shuriken)],
            // Reach.LeverDoor.CeilingSL
            [skill(Bash)],
            [skill(Hammer)],
            // [skill(Spear), (energy_fragment(), 2)],
            [skill(Launch)],
            // Reach.JuggleSoup.SnowSL
            [skill(Burrow)],
            // Reach.BelowTPMortar.SL
            [skill(Glide)],
            [skill(DoubleJump), shard(TripleJump)],
            [skill(DoubleJump), skill(Dash)],
            // [skill(DoubleJump), skill(Sword)],
            // [skill(Dash), skill(Sword)],
        ]),
    );
}

#[test]
fn depths_spawn_solutions() {
    let mut world = spawn_solutions_prelude("UpperDepths.Teleporter");

    assert_eq_solutions!(
        find_test_solutions(&mut world, &ITEM_POOL, 7),
        make_test_solutions!([
            // TODO these three are invalid solutions, we don't have `BreakWall with` syntax yet so this cannot be written correctly in paths.wotwl
            [skill(Spear), skill(Hammer)],
            [skill(Spear), skill(Sword)],
            [skill(Spear), skill(Blaze)],
            // Depths.SecondKSRoom.RightKS
            [skill(Bow)],
            [skill(Shuriken)],
            [skill(Grenade)],
            [skill(Spear), (energy_fragment(), 2)],
            [skill(Flash), (energy_fragment(), 2)],
            [skill(Flash), skill(DoubleJump), skill(Sword)],
            [skill(Flash), skill(DoubleJump), skill(Hammer)],
            [skill(Flash), skill(Dash), life_fragment()],
            [skill(Launch), skill(Sword)],
            [skill(Launch), skill(Hammer)],
            [skill(Launch), skill(Blaze)],
            // Depths.IlluminableTunnel.HiveSL
            [skill(Flash), skill(Bash)],
            [skill(Flash), skill(Launch)],
            [skill(Launch), skill(Dash)],
            [skill(Dash), life_fragment(), skill(Bash)],
            [
                skill(Dash),
                life_fragment(),
                skill(Grapple),
                skill(DoubleJump),
                skill(Sword)
            ],
            [
                skill(Dash),
                life_fragment(),
                skill(Grapple),
                skill(DoubleJump),
                skill(Hammer)
            ],
            [
                skill(Dash),
                life_fragment(),
                skill(Grapple),
                skill(DoubleJump),
                skill(Blaze),
                (energy_fragment(), 2)
            ],
        ]),
    );
}

#[test]
fn pools_spawn_solutions() {
    let mut world = spawn_solutions_prelude("EastPools.Teleporter");
    world.store_clean_water(true, &CommandsOutput::NONE);
    world.store_boolean(Teleporter::CENTRAL_POOLS_ID, true, &CommandsOutput::NONE);

    assert_eq_solutions!(
        find_test_solutions(&mut world, &ITEM_POOL, 7),
        make_test_solutions!([
            // Pools.CentralTPSwim.Shard
            [skill(Bash)],
            // Pools.AboveCentralTP.SL
            [skill(WaterDash), skill(Grapple), skill(DoubleJump)],
            [skill(WaterDash), skill(Grapple), skill(Dash), skill(Sword)],
            [
                skill(WaterDash),
                skill(DoubleJump),
                shard(TripleJump),
                skill(Dash)
            ],
            [skill(Launch)],
        ]),
    );
}

#[test]
fn feeding_grounds_spawn_solutions() {
    let mut world = spawn_solutions_prelude("LowerWastes.FeedingGroundsTP");

    assert_eq_solutions!(
        find_test_solutions(&mut world, &ITEM_POOL, 7),
        make_test_solutions!([
            // Wastes.FeedingGrounds.Ore
            [skill(Burrow)],
            // Wastes.TornBridge.HiddenSL
            [skill(DoubleJump), shard(TripleJump)],
            [skill(DoubleJump), skill(Grapple)],
            [skill(Bash), skill(Grenade), skill(DoubleJump)],
            [skill(Bash), skill(Grenade), skill(Dash)],
            [skill(Bash), skill(Grenade), life_fragment()],
            [skill(Bash), skill(Grenade), skill(Glide), skill(Sword)],
            [skill(Bash), skill(Grenade), skill(Glide), skill(Hammer)],
            [skill(Grapple), skill(Dash)],
            [skill(Grapple), skill(Sword), life_fragment()],
            [skill(Grapple), skill(Glide), skill(Sword)],
            [skill(Grapple), skill(Glide), skill(Hammer)],
            [skill(Launch)],
        ]),
    );
}

#[test]
fn central_wastes_spawn_solutions() {
    let mut world = spawn_solutions_prelude("LowerWastes.CentralTP");

    assert_eq_solutions!(
        find_test_solutions(&mut world, &ITEM_POOL, 7),
        make_test_solutions!([
            // Wastes.TreeToCentralTPArc.SandLF
            [skill(Burrow)],
            // Wastes.CentralTP.BreakWallOre
            [skill(DoubleJump), skill(Sword)],
            [skill(DoubleJump), skill(Hammer)],
            [skill(DoubleJump), shard(TripleJump), skill(Bow)],
            [skill(DoubleJump), shard(TripleJump), skill(Shuriken)],
            [skill(DoubleJump), shard(TripleJump), skill(Blaze), (energy_fragment(), 2)],
            [skill(DoubleJump), shard(TripleJump), skill(Grenade), (energy_fragment(), 2)],
            [skill(DoubleJump), shard(TripleJump), skill(Spear), (energy_fragment(), 2)],
            [skill(Bash), skill(Grenade), skill(Sword)],
            [skill(Bash), skill(Grenade), skill(Hammer)],
            [skill(Bash), skill(Grenade), skill(DoubleJump), skill(Bow)],
            [skill(Bash), skill(Grenade), skill(DoubleJump), skill(Shuriken)],
            [skill(Bash), skill(Grenade), skill(DoubleJump), (energy_fragment(), 2)],
            [skill(Bash), skill(Grenade), skill(Glide), skill(Bow), (energy_fragment(), 3)],
            [skill(Bash), skill(Grenade), skill(Dash), skill(Bow), (energy_fragment(), 3)],
            [skill(Launch), skill(Sword)],
            [skill(Launch), skill(Hammer)],
            [skill(Launch), skill(Bow)],
            [skill(Launch), skill(Shuriken)],
            [skill(Launch), skill(Blaze), (energy_fragment(), 2)],
            [skill(Launch), skill(Grenade), (energy_fragment(), 2)],
            [skill(Launch), skill(Spear), (energy_fragment(), 2)],
        ]),
    );
}

#[test]
fn upper_wastes_spawn_solutions() {
    let mut world = spawn_solutions_prelude("UpperWastes.Teleporter");

    assert_eq_solutions!(
        find_test_solutions(&mut world, &ITEM_POOL, 7),
        make_test_solutions!([
            // Wastes.BeforeSpinLasers.SandSL
            [skill(Burrow)],
            // Wastes.Seed
            [
                skill(Bash),
                skill(Grenade),
                skill(DoubleJump),
                shard(TripleJump),
                skill(Dash)
            ],
            [
                skill(Bash),
                skill(Grenade),
                skill(DoubleJump),
                shard(TripleJump),
                skill(Glide)
            ],
            [
                skill(Bash),
                skill(Grenade),
                skill(DoubleJump),
                shard(TripleJump),
                skill(Sword)
            ],
            [
                skill(Bash),
                skill(Grenade),
                skill(DoubleJump),
                shard(TripleJump),
                life_fragment()
            ],
            [
                skill(Bash),
                skill(Grenade),
                (energy_fragment(), 2),
                skill(DoubleJump),
                shard(TripleJump)
            ],
            [skill(Launch), skill(DoubleJump), skill(Sword)],
            [skill(Launch), skill(DoubleJump), skill(Hammer)],
            [skill(Launch), skill(DoubleJump), shard(TripleJump)],
            [skill(Launch), skill(DoubleJump), skill(Dash)],
            [skill(Launch), skill(Bash)],
        ]),
    );
}

// TODO outdated since the paths were analyzed when logic was rather incomplete around Willow.Entrance.SL, reanalyze
// #[test]
// fn willow_spawn_solutions() {
//     test_logger();

//     let settings = WorldSettings::difficulty_default(Difficulty::Gorlek);
//     let mut world = test_world(&*REGIONLESS_GRAPH, &settings, "WillowsEnd.InnerTP");
//     world.traverse_spawn(&CommandsOutput::NONE);

//     assert_eq_solutions!(
//         find_test_solutions(&mut world, &ITEM_POOL, 7),
//         make_test_solutions!([
//             // anchor WillowsEnd.Entry
//             // [skill(Sword)],
//             // [skill(Hammer)],
//             // [skill(Bow)],
//             // [skill(Shuriken)],
//             // [skill(Blaze), (energy_fragment(), 2)],
//             // [skill(Grenade), (energy_fragment(), 2)],
//             // [skill(Spear), (energy_fragment(), 2)],
//             // [skill(DoubleJump), skill(Dash)],
//             // [skill(DoubleJump), shard(TripleJump), (life_fragment(), 3)],
//             // [skill(Glide)],
//             // [skill(Bash), (life_fragment(), 3), skill(DoubleJump)],
//             // [skill(Bash), (life_fragment(), 3), skill(Dash)],
//             // [skill(Launch)],
//             // Willow.Entrance.SL
//             [
//                 skill(Bash),
//                 skill(Grenade),
//                 (energy_fragment(), 2),
//                 skill(DoubleJump)
//             ],
//             [
//                 skill(Bash),
//                 skill(Grenade),
//                 (energy_fragment(), 2),
//                 skill(Dash)
//             ],
//             [
//                 skill(Bash),
//                 skill(Grenade),
//                 (energy_fragment(), 2),
//                 skill(Sword)
//             ],
//             [
//                 skill(Bash),
//                 skill(Grenade),
//                 (energy_fragment(), 2),
//                 skill(Hammer)
//             ],
//             [
//                 skill(Bash),
//                 skill(Grenade),
//                 skill(DoubleJump),
//                 shard(TripleJump),
//                 skill(Sword)
//             ],
//             [
//                 skill(Bash),
//                 skill(Grenade),
//                 skill(DoubleJump),
//                 shard(TripleJump),
//                 skill(Hammer)
//             ],
//             [
//                 skill(Bash),
//                 skill(Grenade),
//                 skill(DoubleJump),
//                 shard(TripleJump),
//                 skill(Bow)
//             ],
//             [
//                 skill(Bash),
//                 skill(Grenade),
//                 skill(DoubleJump),
//                 shard(TripleJump),
//                 skill(Shuriken)
//             ],
//             [
//                 skill(Bash),
//                 skill(Grenade),
//                 skill(DoubleJump),
//                 shard(TripleJump),
//                 skill(Dash)
//             ],
//             [
//                 skill(Bash),
//                 skill(Grenade),
//                 skill(DoubleJump),
//                 shard(TripleJump),
//                 skill(Glide)
//             ],
//             [
//                 skill(Bash),
//                 skill(Grenade),
//                 skill(DoubleJump),
//                 shard(TripleJump),
//                 (life_fragment(), 3)
//             ],
//             [skill(Launch)],
//             // Willow.SecretPortal.Ore
//             [
//                 skill(Grapple),
//                 skill(DoubleJump),
//                 shard(TripleJump),
//                 skill(Glide)
//             ],
//         ]),
//     );
// }

#[test]
fn burrows_spawn_solutions() {
    let mut world = spawn_solutions_prelude("MidnightBurrows.Teleporter");

    assert_eq_solutions!(
        find_test_solutions(&mut world, &ITEM_POOL, 7),
        make_test_solutions!([
            // Burrows.SpikesKS
            [skill(DoubleJump)],
            [skill(Dash)],
            [skill(Glide)],
            [skill(Sword)],
            [skill(Hammer)],
            // TODO this doesn't get found because it provides better orbs for a
            // to a connection which has already been solved...
            // [skill(Bash)],
            [skill(Launch)],
            [life_fragment()],
            [skill(Regenerate)],
        ]),
    );
}
