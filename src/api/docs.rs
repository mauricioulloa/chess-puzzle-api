//! The OpenAPI description, generated from the handler annotations so it
//! cannot drift from the code it documents.

use crate::api::errors::ErrorBody;
use crate::api::handlers;
use crate::api::models::*;
use utoipa::OpenApi;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "chess-puzzle-api",
        version = env!("CARGO_PKG_VERSION"),
        description = "Random chess puzzles by rating and theme, from the Lichess puzzle \
                       database (CC0). The `fen` of a puzzle is the position *before* the \
                       opponent's move: apply `initialMove` to reach the position to solve. \
                       Solutions are served only by the solution endpoint.",
        contact(name = "Mauri Ulloa", url = "https://mauriulloa.com"),
        license(name = "MIT", url = "https://opensource.org/licenses/MIT")
    ),
    paths(
        handlers::random,
        handlers::by_id,
        handlers::solution,
        handlers::themes,
        handlers::stats,
        handlers::health,
        handlers::usage,
    ),
    components(schemas(
        PuzzleResponse,
        SolutionResponse,
        ThemeResponse,
        ThemesResponse,
        RatingBand,
        StatsResponse,
        Source,
        HealthResponse,
        UsageResponse,
        UsageTotals,
        DailyTally,
        Tally,
        PopularFilters,
        ErrorBody,
    )),
    tags(
        (name = "puzzles", description = "Fetching puzzles and their solutions"),
        (name = "reference", description = "Theme catalogue, dataset statistics and health"),
    )
)]
pub struct ApiDoc;

/// A documentation page that pulls its renderer from a CDN.
///
/// The alternative, vendoring Swagger UI into the binary, adds a download to
/// every build — including the Docker build — to ship a page most callers
/// never open. The spec itself is served locally and is what tooling consumes.
const DOCS_HTML: &str = r#"<!doctype html>
<html lang="en">
  <head>
    <title>chess-puzzle-api reference</title>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <meta name="description" content="Reference for a free HTTP and MCP API serving random chess puzzles by rating and theme, from the Lichess database." />
    <link rel="canonical" href="__BASE__/docs">
    <link rel="icon" href="/favicon.svg" type="image/svg+xml">
  </head>
  <body>
    <script id="api-reference" data-url="/openapi.json"></script>
    <script src="https://cdn.jsdelivr.net/npm/@scalar/api-reference"></script>
  </body>
</html>
"#;

/// The page, naming the host it was reached on as its canonical URL.
pub fn docs_page(base_url: &str) -> String {
    DOCS_HTML.replace("__BASE__", base_url)
}

/// The spec as pretty-printed JSON, exactly as `openapi.json` holds it.
pub fn spec_json() -> anyhow::Result<String> {
    Ok(serde_json::to_string_pretty(&ApiDoc::openapi())?)
}
