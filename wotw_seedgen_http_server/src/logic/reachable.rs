use ordered_float::OrderedFloat;
use tokio::sync::RwLockReadGuard;
use wotw_seedgen::{
    World,
    data::{
        UberIdentifier,
        assets::UberStateValue,
        seed_language::{
            output::{CommandsOutput, UberStateEventBindings},
            simulate::Simulation,
        },
    },
    seed::SeedgenInfo,
};

use crate::{
    assets::Cache,
    error::{Error, Result},
};

pub fn reachable(
    cache: &RwLockReadGuard<Cache>,
    current_uber_states: Vec<(UberIdentifier, OrderedFloat<f32>)>,
    seedgen_info: SeedgenInfo,
) -> Result<Vec<usize>> {
    let SeedgenInfo {
        universe_settings,
        world_index,
        spawn_identifier,
        logical_state_sets,
        git_info: _,
    } = seedgen_info;

    let graph = cache.graph.get()?;

    let spawn = graph.find_node(&spawn_identifier).map_err(Error::Custom)?;

    let settings = universe_settings
        .world_settings
        .get(world_index)
        .ok_or_else(|| "world_index in seedgen_info out of bounds".to_string())
        .map_err(Error::Custom)?;

    let uber_states = cache.uber_states.get()?.clone();
    let uber_state_data = match &cache.base.uber_state_data {
        Ok(uber_state_data) => uber_state_data,
        Err(err) => return Err(Error::Custom(err.clone())),
    };
    let node_index_to_map_icon_index = cache.node_index_to_map_icon_index.get()?;

    let mut world = World::new(
        graph,
        spawn,
        settings,
        uber_states,
        &mut UberStateEventBindings::default(),
    );

    for (uber_identifier, value) in current_uber_states {
        let data = uber_state_data
            .id_lookup
            .get(&uber_identifier)
            .ok_or_else(|| Error::Custom(format!("Unknown UberIdentifier {uber_identifier}")))?;

        match &data.default_value {
            UberStateValue::Boolean(_) => {
                world.store_boolean(uber_identifier, *value > 0.5, &CommandsOutput::NONE);
            }
            UberStateValue::Integer(_) => {
                world.store_integer(uber_identifier, (*value) as i32, &CommandsOutput::NONE);
            }
            UberStateValue::Float(_) => {
                world.store_float(uber_identifier, *value, &CommandsOutput::NONE);
            }
        }
    }

    for identifier in logical_state_sets {
        world.set_logical_state(&identifier);
    }

    world.traverse_spawn(&CommandsOutput::NONE);

    let mut reached = world
        .reached_indices()
        .filter_map(|index| node_index_to_map_icon_index.get(&index))
        .copied()
        .collect::<Vec<_>>();

    reached.extend(cache.grom_shop_map_icon_index);

    Ok(reached)
}
