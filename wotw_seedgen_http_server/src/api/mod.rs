use std::borrow::Cow;
use std::fmt::{self, Display};
use std::num::ParseIntError;
use std::str::FromStr;

use axum::extract::DefaultBodyLimit;
use axum::response::IntoResponse;
use axum::{
    Json, Router,
    extract::{Query, State},
    routing::post,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use tower_http::cors::{Any, CorsLayer};
use utoipa::{IntoParams, OpenApi, PartialSchema, ToSchema, openapi};
use utoipa_swagger_ui::SwaggerUi;
use wotw_seedgen::data::UniverseSettings;
use wotw_seedgen::data::assets::ChangedAssets;
use wotw_seedgen::data::seed_language::output::{CommandArea, UberStateEvent};

use crate::generate::{GenerateError, GenerateResult};
use crate::{RouterState, generate};

pub mod assets;
pub mod logic;
pub mod plandos;
pub mod presets;
pub mod settings;
pub mod snippets;
pub mod spoilers;

const GENERATE: &str = "/generate";

pub fn router(cache: RouterState) -> Router {
    let cors = CorsLayer::new()
        .allow_headers(Any)
        .allow_methods(Any)
        .allow_origin(Any);

    Router::new()
        .route(GENERATE, post(generate))
        .nest(logic::LOGIC, logic::router())
        .nest(settings::SETTINGS, settings::router())
        .nest(presets::PRESETS, presets::router())
        .nest(snippets::SNIPPETS, snippets::router())
        .nest(plandos::PLANDO, plandos::router())
        .nest(spoilers::SPOILERS, spoilers::router())
        .nest(assets::ASSETS, assets::router())
        .layer(cors)
        .layer(DefaultBodyLimit::disable())
        .merge(SwaggerUi::new("/docs").url(
            "/docs/wotw-seedgen-openapi.json",
            Docs::openapi_no_operation_ids(),
        ))
        .with_state(cache)
}

#[derive(OpenApi)]
#[openapi(
    paths(generate),
    nest(
        (path = logic::LOGIC, api = logic::Docs, tags = [logic::TAG]),
        (path = settings::SETTINGS, api = settings::Docs, tags = [settings::TAG]),
        (path = presets::PRESETS, api = presets::Docs, tags = [presets::TAG]),
        (path = snippets::SNIPPETS, api = snippets::Docs, tags = [snippets::TAG]),
        (path = plandos::PLANDO, api = plandos::Docs, tags = [plandos::TAG]),
        (path = spoilers::SPOILERS, api = spoilers::Docs, tags = [spoilers::TAG]),
        (path = assets::ASSETS, api = assets::Docs, tags = [assets::TAG, logic::TAG, presets::TAG, snippets::TAG, plandos::TAG]),
    ),
    // manually add things here that get missed by automatic collection
    components(schemas(
        // UberStateEvent is missed because for no_recursion it makes more sense to consider it high in the hierarchy
        // but in current practice it's a relatively low leaf of spoiler and gets filtered
        UberStateEvent,
        // CommandArea is missed because it's currently only referenced inside an operation which is forced to
        // add no_recursion indiscriminately because it's impossible to add the attribute on specific generic
        // types passed to it
        CommandArea,
        // LogLevelFilter is missed because oriShrug
        LogLevelFilter,
        ChangedAssets
    )),
)]
struct Docs;

impl Docs {
    /// `utoipa` [does not support `None` as `operation_id`][utoipa-attributes], rather it will default to the function name.
    /// That, however, creates duplicate ids which is [forbidden by OpenAPI][operationid].
    /// To resolve the issue, we purge all operation ids after `utoipa` is done generating.
    ///
    /// [utoipa-attributes]: https://docs.rs/utoipa/latest/utoipa/attr.path.html#path-attributes
    /// [operationid]: https://swagger.io/docs/specification/v3_0/paths-and-operations/#operationid
    fn openapi_no_operation_ids() -> openapi::OpenApi {
        let mut openapi = Self::openapi();

        for path in openapi.paths.paths.values_mut() {
            for operation in [
                &mut path.get,
                &mut path.put,
                &mut path.post,
                &mut path.delete,
                &mut path.options,
                &mut path.head,
                &mut path.patch,
                &mut path.trace,
            ]
            .into_iter()
            .flatten()
            {
                operation.operation_id = None;
            }
        }

        openapi
    }
}

// Can't dedup cbor documentations because utoipa doesn't catch #[doc = macro!()] attributes......

/// Generate a seed
///
/// Response will be in CBOR format
///
/// ```cddl
/// universe = {
///     worlds: [ +bstr ],
///     ? json_spoiler: tstr,
///     ? text_spoiler: tstr,
///     logs: [ *record ],
/// }
///
/// record = {
///     level: level,
///     message: tstr
/// }
///
/// level = "ERROR" / "WARN" / "INFO" / "DEBUG" / "TRACE"
/// ```
#[utoipa::path(
    post,
    path = GENERATE,
    params(GenerateQuery),
    responses(
        (status = OK, body = Vec<u8>),
        (status = UNPROCESSABLE_ENTITY, body = String),
        (status = INTERNAL_SERVER_ERROR, body = GenerateError),
    ),
)]
async fn generate(
    State(cache): State<RouterState>,
    Query(query): Query<GenerateQuery>,
    Json(body): Json<UniverseSettings>,
) -> GenerateResult<impl IntoResponse> {
    let cache = cache.read().await;

    Ok((
        [("Content-Type", "application/cbor")],
        generate::generate(query, &body, cache)?,
    ))
}

#[derive(Deserialize, IntoParams)]
pub struct GenerateQuery {
    #[param(inline)]
    pub json_spoiler: Option<JsonSpoilerKind>,
    pub text_spoiler: Option<bool>,
    pub max_log_level: Option<LogLevelFilter>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum JsonSpoilerKind {
    NoCommands,
    Full,
}

#[derive(Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "UPPERCASE")]
#[schema(default = LogLevelFilter::default)]
pub enum LogLevelFilter {
    Off,
    Error,
    Warn,
    #[default]
    Info,
    Debug,
    Trace,
}

impl From<LogLevelFilter> for log::LevelFilter {
    fn from(value: LogLevelFilter) -> Self {
        match value {
            LogLevelFilter::Off => log::LevelFilter::Off,
            LogLevelFilter::Error => log::LevelFilter::Error,
            LogLevelFilter::Warn => log::LevelFilter::Warn,
            LogLevelFilter::Info => log::LevelFilter::Info,
            LogLevelFilter::Debug => log::LevelFilter::Debug,
            LogLevelFilter::Trace => log::LevelFilter::Trace,
        }
    }
}

#[derive(Clone, Serialize, ToSchema)]
#[serde(tag = "status", content = "value")]
pub enum SchemaResult<T, E> {
    Ok(T),
    Err(E),
}

impl<T, E> SchemaResult<T, E> {
    pub fn as_result(&self) -> Result<&T, &E> {
        match self {
            Self::Ok(t) => Ok(t),
            Self::Err(e) => Err(e),
        }
    }
}

impl<T, E> From<Result<T, E>> for SchemaResult<T, E> {
    fn from(value: Result<T, E>) -> Self {
        match value {
            Ok(t) => Self::Ok(t),
            Err(e) => Self::Err(e),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Hash(pub u64);

impl Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:x}", self.0)
    }
}

impl FromStr for Hash {
    type Err = ParseIntError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        u64::from_str_radix(s, 16).map(Self)
    }
}

impl Serialize for Hash {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        self.to_string().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Hash {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        <&str>::deserialize(deserializer)?
            .parse()
            .map_err(D::Error::custom)
    }
}

impl PartialSchema for Hash {
    fn schema() -> openapi::RefOr<openapi::schema::Schema> {
        String::schema()
    }
}

impl ToSchema for Hash {
    fn name() -> Cow<'static, str> {
        String::name()
    }
}

#[cfg(test)]
#[test]
fn openapi() {
    Docs::openapi_no_operation_ids();
}
