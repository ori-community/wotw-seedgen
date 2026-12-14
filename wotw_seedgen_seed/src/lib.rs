pub use wotw_seedgen_data as data;

pub mod assembly;

mod compile;
mod package;
mod plando_attributes;
mod seedgen_info;

pub use package::SeedReader;
pub use plando_attributes::PlandoAttributes;
pub use seedgen_info::SeedgenInfo;

use assembly::{Assembly, Command};
use indexmap::IndexMap;
use rustc_hash::{FxBuildHasher, FxHashMap};
use serde::Serialize;
use std::error::Error;
use wotw_seedgen_data::seed_language::output::{
    CommandsOutput, DebugOutput, GameDifficultyConfigs, IntermediateOutput, PlaceholderMap,
    PreloadOutput,
};
use wotw_seedgen_data::Position;

use crate::compile::CompileContext;

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub const FORMAT_VERSION: &str = "0.0.0";

// TODO the settings crate doesn't implement Eq on its types, why?
/// Everything necessary to package a seed for one world
#[derive(Debug, Clone, PartialEq)]
pub struct Seed {
    pub format_version: &'static str,
    pub preload: Preload,
    pub assembly: Assembly,
    pub seedgen_info: Option<SeedgenInfo>,
    pub plando_attributes: Option<PlandoAttributes>,
    pub assets: FxHashMap<String, Vec<u8>>,
}

impl Seed {
    pub fn new(
        mut output: IntermediateOutput,
        placeholder_map: PlaceholderMap,
        debug: bool,
    ) -> Self {
        output.purge_only_simulation();

        let mut context = CompileContext::new(placeholder_map);

        let CommandsOutput { events, lookup } = output.commands;
        context.compile_lookup(lookup);
        let triggers = context.compile_triggers(events);

        output.preload.tags.sort_unstable();

        let mut seed = Self {
            format_version: FORMAT_VERSION,
            preload: Preload::new(output.preload),
            assembly: Assembly {
                triggers,
                command_lookup: context.command_lookup,
            },
            seedgen_info: None,
            plando_attributes: None,
            assets: output.assets.icons.into_iter().collect(), // TODO decide on a consistent data structure
        };

        if debug {
            let debug_data = DebugData {
                compiler_data: output.assets.debug.unwrap_or_default(),
                indexed_lookup: seed
                    .assembly
                    .command_lookup
                    .iter()
                    .cloned()
                    .enumerate()
                    .collect(),
            };

            seed.assets.insert(
                "debug.json".to_string(),
                serde_json::to_vec_pretty(&debug_data).unwrap(),
            );
        }

        seed
    }

    pub fn with_seedgen_info(mut self, seedgen_info: SeedgenInfo) -> Self {
        self.preload.slug = Some(seedgen_info.universe_settings.slugify());
        self.seedgen_info = Some(seedgen_info);
        self
    }

    pub fn with_plando_attributes(mut self, plando_attributes: PlandoAttributes) -> Self {
        self.plando_attributes = Some(plando_attributes);
        self
    }
}

/// Contains information relevant while still in the main menu.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preload {
    /// May be displayed as brief summary of the settings
    pub tags: Vec<String>,
    /// For preloading before starting the savefile
    pub spawn: Position,
    /// Identical for seeds with the same universe settings (including the rng seed)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    /// Customizations for the vanilla difficulty selection
    pub game_difficulties: GameDifficultyConfigs,
}

impl Preload {
    fn new(output: PreloadOutput) -> Self {
        Self {
            tags: output.tags,
            spawn: output.spawn.unwrap_or(Position::new(-799., -4310.)),
            slug: None,
            game_difficulties: output.game_difficulties,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DebugData {
    compiler_data: DebugOutput,
    indexed_lookup: IndexMap<usize, Vec<Command>, FxBuildHasher>,
}
