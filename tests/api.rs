//! End-to-end tests for the query layer and the HTTP surface, running against
//! a database built from the committed CSV fixture.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use chess_puzzle_api::api::origin::Origin;
use chess_puzzle_api::api::query::{PuzzleFilter, Sampler, ThemesMode};
use chess_puzzle_api::api::routes;
use chess_puzzle_api::auth::keys::KeyStore;
use chess_puzzle_api::auth::middleware::AuthState;
use common::fixture_sampler;
use http_body_util::BodyExt;
use serde_json::Value;
use std::sync::Arc;
use tower::ServiceExt;

/// A limit high enough that these tests never trip it; rate limiting has its
/// own suite.
fn permissive_auth() -> Arc<AuthState> {
    Arc::new(AuthState::new(
        KeyStore::in_memory().expect("key store"),
        u32::MAX,
        false,
    ))
}

async fn get(sampler: Arc<Sampler>, uri: &str) -> (StatusCode, Value) {
    let response = routes::router(sampler, permissive_auth(), &[], None)
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .expect("request");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

// --- the one that matters most -------------------------------------------

#[tokio::test]
async fn no_endpoint_but_solution_reveals_the_answer() {
    let (_dir, sampler) = fixture_sampler();

    for uri in [
        "/v1/puzzles/random",
        "/v1/puzzles/random?count=5",
        "/v1/puzzles/00008",
    ] {
        let (status, body) = get(Arc::clone(&sampler), uri).await;
        assert_eq!(status, StatusCode::OK, "{uri}");

        let serialised = body.to_string();
        assert!(
            !serialised.contains("solution"),
            "{uri} leaked a solution field"
        );
        // 00008's answer starts e6e7 / Rxe7. The opponent's move (f2g3, Bxg3)
        // is not the answer and is allowed to appear.
        assert!(!serialised.contains("e6e7"), "{uri} leaked solution moves");
        assert!(
            !serialised.contains("Rxe7"),
            "{uri} leaked the solution in SAN"
        );
    }
}

#[tokio::test]
async fn the_solution_endpoint_returns_the_moves_after_the_opponents() {
    let (_dir, sampler) = fixture_sampler();
    let (status, body) = get(sampler, "/v1/puzzles/00008/solution").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["initialMove"], "f2g3");
    assert_eq!(
        body["solution"],
        serde_json::json!(["e6e7", "b2b1", "b3c1", "b1c1", "h6c1"])
    );
}

// --- routing and errors ---------------------------------------------------

#[tokio::test]
async fn random_is_not_swallowed_by_the_id_route() {
    let (_dir, sampler) = fixture_sampler();

    let (status, body) = get(Arc::clone(&sampler), "/v1/puzzles/random").await;
    assert_eq!(status, StatusCode::OK);
    assert_ne!(
        body["id"], "random",
        "static route must win over the {{id}} route"
    );

    let (status, _) = get(sampler, "/v1/puzzles/definitelynotanid").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn bad_parameters_are_rejected_rather_than_ignored() {
    let (_dir, sampler) = fixture_sampler();

    for (uri, expected) in [
        ("/v1/puzzles/random?themes=frok", StatusCode::BAD_REQUEST),
        ("/v1/puzzles/random?count=0", StatusCode::BAD_REQUEST),
        ("/v1/puzzles/random?count=51", StatusCode::BAD_REQUEST),
        (
            "/v1/puzzles/random?themesMode=maybe",
            StatusCode::BAD_REQUEST,
        ),
        (
            "/v1/puzzles/random?rating=1500&ratingMin=1200",
            StatusCode::BAD_REQUEST,
        ),
        ("/v1/puzzles/random?tolerance=50", StatusCode::BAD_REQUEST),
        ("/v1/puzzles/random?typo=1", StatusCode::BAD_REQUEST),
    ] {
        let (status, _) = get(Arc::clone(&sampler), uri).await;
        assert_eq!(status, expected, "{uri}");
    }
}

#[tokio::test]
async fn out_of_range_ratings_name_the_parameter_the_caller_typed() {
    let (_dir, sampler) = fixture_sampler();
    let (status, body) = get(sampler, "/v1/puzzles/random?rating=9999").await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    let message = body["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("9999"),
        "error should quote what the caller typed, got: {message}"
    );
}

#[tokio::test]
async fn an_impossible_filter_is_a_no_match_not_an_empty_success() {
    let (_dir, sampler) = fixture_sampler();
    let (status, body) = get(sampler, "/v1/puzzles/random?ratingMin=3900&ratingMax=4000").await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "no_match");
}

// --- sampling semantics ---------------------------------------------------

#[tokio::test]
async fn batch_returns_distinct_puzzles_and_caps_at_what_exists() {
    let (_dir, sampler) = fixture_sampler();
    // The fixture only holds nine puzzles; asking for 20 must not hang or
    // repeat, it must return the nine that exist.
    let (status, body) = get(sampler, "/v1/puzzles/random?count=20").await;

    assert_eq!(status, StatusCode::OK);
    let puzzles = body["puzzles"].as_array().expect("array");
    assert_eq!(puzzles.len(), 9);

    let mut ids: Vec<&str> = puzzles.iter().map(|p| p["id"].as_str().unwrap()).collect();
    ids.sort_unstable();
    let distinct = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), distinct, "a batch must not repeat a puzzle");
}

#[test]
fn filters_are_honoured_across_many_draws() {
    let (_dir, sampler) = fixture_sampler();
    let fork = sampler.catalog.get("fork").expect("fork theme").id;
    let endgame = sampler.catalog.get("endgame").expect("endgame theme").id;

    let filter = PuzzleFilter {
        include: vec![fork],
        exclude: vec![endgame],
        ..Default::default()
    };

    let mut seen = Vec::new();
    for _ in 0..40 {
        let rows = sampler.random(&filter, 1).expect("sample");
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert!(row.mask.contains(fork), "{} lacks fork", row.puzzle_id);
        assert!(
            !row.mask.contains(endgame),
            "{} should have been excluded",
            row.puzzle_id
        );
        seen.push(row.puzzle_id.clone());
    }
    // 000rO is the only fixture puzzle with fork and without endgame.
    assert!(seen.iter().all(|id| id == "000rO"));
}

#[test]
fn rating_bounds_are_respected() {
    let (_dir, sampler) = fixture_sampler();
    let filter = PuzzleFilter {
        rating_min: Some(1500),
        rating_max: Some(1700),
        ..Default::default()
    };

    for _ in 0..40 {
        for row in sampler.random(&filter, 1).expect("sample") {
            assert!(
                (1500..=1700).contains(&row.rating),
                "{} rated {} escaped the band",
                row.puzzle_id,
                row.rating
            );
        }
    }
}

#[test]
fn unconstrained_sampling_eventually_reaches_every_puzzle() {
    let (_dir, sampler) = fixture_sampler();
    let filter = PuzzleFilter::default();

    let mut seen = std::collections::HashSet::new();
    for _ in 0..400 {
        for row in sampler.random(&filter, 1).expect("sample") {
            seen.insert(row.puzzle_id.clone());
        }
    }
    assert_eq!(
        seen.len(),
        9,
        "uniform sampling must cover all nine puzzles"
    );
}

#[test]
fn any_mode_can_return_either_theme() {
    let (_dir, sampler) = fixture_sampler();
    let pin = sampler.catalog.get("pin").expect("pin").id;
    let fork = sampler.catalog.get("fork").expect("fork").id;

    let filter = PuzzleFilter {
        include: vec![pin, fork],
        mode: ThemesMode::Any,
        ..Default::default()
    };

    let mut seen = std::collections::HashSet::new();
    for _ in 0..200 {
        for row in sampler.random(&filter, 1).expect("sample") {
            assert!(row.mask.contains(pin) || row.mask.contains(fork));
            seen.insert(row.puzzle_id.clone());
        }
    }
    // 000ul has pin; 000rO and 0013r have fork.
    assert!(
        seen.len() >= 3,
        "any-mode should reach all three, saw {seen:?}"
    );
}

#[test]
fn solver_colour_is_the_opposite_of_the_fen_side_to_move() {
    let (_dir, sampler) = fixture_sampler();

    let row = sampler
        .by_puzzle_id("00008")
        .expect("query")
        .expect("found");
    // FEN says black to move; that move is the opponent's, so white solves.
    assert!(row.fen.contains(" b "));
    assert_eq!(row.solver_color(), "white");
    assert_eq!(row.initial_move(), "f2g3");
}

// --- notation ------------------------------------------------------------

#[tokio::test]
async fn puzzles_carry_san_alongside_uci() {
    let (_dir, sampler) = fixture_sampler();
    let (status, body) = get(sampler, "/v1/puzzles/00008").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["initialMove"], "f2g3",
        "UCI stays for existing clients"
    );
    assert_eq!(body["initialMoveSan"], "Bxg3");
    // `fen` remains the dataset's, before the opponent moved; `positionFen` is
    // what the player actually faces.
    assert!(body["fen"].as_str().unwrap().contains(" b "));
    assert!(body["positionFen"].as_str().unwrap().contains(" w "));
    assert!(
        body["analysisUrl"]
            .as_str()
            .unwrap()
            .starts_with("https://lichess.org/analysis/")
    );
}

#[tokio::test]
async fn the_solution_comes_in_both_notations() {
    let (_dir, sampler) = fixture_sampler();
    let (status, body) = get(sampler, "/v1/puzzles/00008/solution").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["solution"],
        serde_json::json!(["e6e7", "b2b1", "b3c1", "b1c1", "h6c1"])
    );
    assert_eq!(
        body["solutionSan"],
        serde_json::json!(["Rxe7", "Qb1+", "Nc1", "Qxc1+", "Qxc1"]),
        "SAN must line up index for index with UCI"
    );
}

#[tokio::test]
async fn the_board_is_opt_in() {
    let (_dir, sampler) = fixture_sampler();

    let (_, without) = get(Arc::clone(&sampler), "/v1/puzzles/00008").await;
    assert!(without["board"].is_null(), "the board is the largest field");

    let (_, with) = get(sampler, "/v1/puzzles/00008?board=true").await;
    let board = with["board"].as_str().expect("board");
    assert_eq!(board.lines().count(), 9);
    assert!(board.ends_with("a b c d e f g h"));
    // The bishop has already taken on g3 in the position handed to the player.
    assert!(board.lines().nth(5).unwrap().contains('b'));
}

// --- discovery -----------------------------------------------------------

async fn raw(sampler: Arc<Sampler>, uri: &str) -> (StatusCode, String, String) {
    let response = routes::router(sampler, permissive_auth(), &[], None)
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .expect("request");
    let status = response.status();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    (
        status,
        content_type,
        String::from_utf8_lossy(&bytes).to_string(),
    )
}

#[tokio::test]
async fn the_root_serves_a_landing_page_rather_than_a_404() {
    let (_dir, sampler) = fixture_sampler();
    let (status, content_type, body) = raw(sampler, "/").await;

    assert_eq!(status, StatusCode::OK);
    assert!(content_type.starts_with("text/html"));
    assert!(body.contains("chess-puzzle-api"));
    assert!(body.contains("/docs") && body.contains("/openapi.json"));
}

#[tokio::test]
async fn llms_txt_is_served_as_markdown() {
    let (_dir, sampler) = fixture_sampler();
    let (status, content_type, body) = raw(sampler, "/llms.txt").await;

    assert_eq!(status, StatusCode::OK);
    assert!(
        content_type.starts_with("text/markdown"),
        "got {content_type}"
    );
    assert!(body.starts_with("# chess-puzzle-api"));
}

#[tokio::test]
async fn discovery_pages_quote_the_host_they_were_reached_on() {
    let (_dir, sampler) = fixture_sampler();
    let response = routes::router(sampler, permissive_auth(), &[], None)
        .oneshot(
            Request::builder()
                .uri("/llms.txt")
                .header("host", "puzzles.example.org")
                .header("x-forwarded-proto", "https")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .expect("request");
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    let body = String::from_utf8_lossy(&bytes);

    assert!(
        body.contains("https://puzzles.example.org/v1/puzzles/random"),
        "examples must work where the caller actually is"
    );
    assert!(!body.contains("localhost"));
}

async fn raw_on_host(sampler: Arc<Sampler>, uri: &str, host: &str) -> (StatusCode, String) {
    let response = routes::router(sampler, permissive_auth(), &[], None)
        .oneshot(
            Request::builder()
                .uri(uri)
                .header("host", host)
                .header("x-forwarded-proto", "https")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .expect("request");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    (status, String::from_utf8_lossy(&bytes).to_string())
}

#[tokio::test]
async fn robots_txt_points_at_the_sitemap_on_the_host_reached() {
    let (_dir, sampler) = fixture_sampler();
    let (status, body) = raw_on_host(sampler, "/robots.txt", "puzzles.example.org").await;

    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Sitemap: https://puzzles.example.org/sitemap.xml"));
}

#[tokio::test]
async fn sitemap_lists_absolute_urls_for_the_public_pages() {
    let (_dir, sampler) = fixture_sampler();
    let (status, content_type, _) = raw(Arc::clone(&sampler), "/sitemap.xml").await;
    let (_, body) = raw_on_host(sampler, "/sitemap.xml", "puzzles.example.org").await;

    assert_eq!(status, StatusCode::OK);
    assert!(
        content_type.starts_with("application/xml"),
        "got {content_type}"
    );
    assert!(body.contains("<loc>https://puzzles.example.org/</loc>"));
    assert!(body.contains("<loc>https://puzzles.example.org/docs</loc>"));
}

#[tokio::test]
async fn the_landing_page_names_its_canonical_url_and_describes_itself() {
    let (_dir, sampler) = fixture_sampler();
    let (_, body) = raw_on_host(sampler, "/", "puzzles.example.org").await;

    assert!(body.contains(r#"<link rel="canonical" href="https://puzzles.example.org/">"#));
    assert!(body.contains(r#"<meta property="og:url" content="https://puzzles.example.org/">"#));
    assert!(body.contains(r#"<script type="application/ld+json">"#));
    assert!(body.contains(r#"<link rel="icon" href="/favicon.svg""#));
}

#[tokio::test]
async fn the_docs_page_names_its_canonical_url() {
    let (_dir, sampler) = fixture_sampler();
    let (status, body) = raw_on_host(sampler, "/docs", "puzzles.example.org").await;

    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(r#"<link rel="canonical" href="https://puzzles.example.org/docs">"#));
}

#[tokio::test]
async fn the_favicon_is_served_as_svg() {
    let (_dir, sampler) = fixture_sampler();
    let (status, content_type, body) = raw(sampler, "/favicon.svg").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(content_type, "image/svg+xml");
    assert!(body.starts_with("<svg"));
}

#[tokio::test]
async fn the_icon_path_browsers_guess_is_not_a_404() {
    let (_dir, sampler) = fixture_sampler();
    let (status, content_type, _) = raw(sampler, "/favicon.ico").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(content_type, "image/svg+xml");
}

#[tokio::test]
async fn a_shared_link_previews_with_an_absolute_image() {
    let (_dir, sampler) = fixture_sampler();
    let (_, body) = raw_on_host(sampler, "/", "puzzles.example.org").await;

    assert!(
        body.contains(r#"<meta property="og:image" content="https://puzzles.example.org/og.png">"#)
    );
    assert!(body.contains(r#"<meta name="twitter:card" content="summary_large_image">"#));
}

#[tokio::test]
async fn the_share_image_is_served_as_png() {
    let (_dir, sampler) = fixture_sampler();
    let response = routes::router(sampler, permissive_auth(), &[], None)
        .oneshot(
            Request::builder()
                .uri("/og.png")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .expect("request");

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "image/png");
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    assert!(bytes.starts_with(b"\x89PNG"));
}

#[tokio::test]
async fn a_configured_public_url_wins_over_the_host_reached() {
    let (_dir, sampler) = fixture_sampler();
    let response = routes::router(
        sampler,
        permissive_auth(),
        &[],
        Some(Origin::parse("https://chess.example.org").unwrap()),
    )
    .oneshot(
        Request::builder()
            .uri("/")
            .header("host", "chess-puzzle-api.fly.dev")
            .body(Body::empty())
            .unwrap(),
    )
    .await
    .expect("request");
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body = String::from_utf8_lossy(&bytes);

    assert!(body.contains(r#"<link rel="canonical" href="https://chess.example.org/">"#));
    assert!(!body.contains("fly.dev"));
}

async fn page_behind(uri: &str, host: &str, proto: &str, trust_proxy_headers: bool) -> String {
    let (_dir, sampler) = fixture_sampler();
    let auth = Arc::new(AuthState::new(
        KeyStore::in_memory().expect("key store"),
        u32::MAX,
        trust_proxy_headers,
    ));
    let response = routes::router(sampler, auth, &[], None)
        .oneshot(
            Request::builder()
                .uri(uri)
                .header("host", host)
                .header("x-forwarded-proto", proto)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .expect("request");
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&bytes).to_string()
}

#[tokio::test]
async fn a_hostile_host_header_never_reaches_the_markup() {
    let hostile = r#"evil.example"><script>alert(1)</script>"#;
    for uri in ["/", "/docs", "/sitemap.xml"] {
        let body = page_behind(uri, hostile, "https", false).await;
        assert!(
            !body.contains("<script>alert"),
            "{uri} echoed the Host header"
        );
        assert!(
            !body.contains("evil.example"),
            "{uri} trusted an invalid Host"
        );
    }
}

#[tokio::test]
async fn a_host_header_carrying_a_path_is_not_an_origin() {
    let body = page_behind("/robots.txt", "evil.example/landing?x=", "https", false).await;
    assert!(!body.contains("evil.example"));
}

#[tokio::test]
async fn the_forwarded_scheme_is_ignored_without_a_trusted_proxy() {
    let body = page_behind("/robots.txt", "puzzles.example.org", "http", false).await;
    assert!(body.contains("Sitemap: https://puzzles.example.org/sitemap.xml"));
}

#[tokio::test]
async fn a_trusted_proxy_can_say_the_request_was_plain_http() {
    let body = page_behind("/robots.txt", "puzzles.example.org", "http", true).await;
    assert!(body.contains("Sitemap: http://puzzles.example.org/sitemap.xml"));
}

#[tokio::test]
async fn a_forged_scheme_is_ignored_even_from_a_trusted_proxy() {
    let body = page_behind("/", "puzzles.example.org", r#"javascript"><b"#, true).await;
    assert!(!body.contains("javascript"));
    assert!(body.contains(r#"<link rel="canonical" href="https://puzzles.example.org/">"#));
}

#[test]
fn dataset_statistics_are_computed_once() {
    let (_dir, sampler) = fixture_sampler();

    let first = sampler.stats().expect("stats");
    let second = sampler.stats().expect("stats again");

    // Same answer, and the second call must not re-run the GROUP BY: the
    // dataset is read-only for the life of the process.
    assert_eq!(first.puzzles, second.puzzles);
    assert_eq!(first.bands.len(), second.bands.len());
    assert!(!first.bands.is_empty());

    let repeated = std::time::Instant::now();
    for _ in 0..1000 {
        sampler.stats().expect("cached");
    }
    assert!(
        repeated.elapsed() < std::time::Duration::from_millis(500),
        "a thousand cached reads should be effectively free, took {:?}",
        repeated.elapsed()
    );
}

#[test]
fn max_pieces_selects_sparse_positions() {
    let (_dir, sampler) = fixture_sampler();
    let all = PuzzleFilter::default();
    let pieces: Vec<u32> = (0..60)
        .flat_map(|_| sampler.random(&all, 1).expect("sample"))
        .map(|row| row.pieces)
        .collect();
    let median = {
        let mut sorted = pieces.clone();
        sorted.sort_unstable();
        sorted[sorted.len() / 2]
    };

    // Both the fast path and the exact fallback have to honour the cap.
    let sparse = PuzzleFilter {
        max_pieces: Some(median),
        ..Default::default()
    };
    for _ in 0..40 {
        for row in sampler.random(&sparse, 1).expect("sample") {
            assert!(
                row.pieces <= median,
                "{} has {} pieces",
                row.puzzle_id,
                row.pieces
            );
        }
    }
}

#[tokio::test]
async fn puzzles_report_their_piece_count_and_can_be_filtered_by_it() {
    let (_dir, sampler) = fixture_sampler();

    let (status, body) = get(Arc::clone(&sampler), "/v1/puzzles/random?maxPieces=32").await;
    assert_eq!(status, StatusCode::OK);
    let pieces = body["pieces"].as_u64().expect("pieces field");
    assert!((2..=32).contains(&pieces));

    for bad in ["maxPieces=1", "maxPieces=33"] {
        let (status, body) = get(Arc::clone(&sampler), &format!("/v1/puzzles/random?{bad}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
        assert!(body["message"].as_str().unwrap().contains("maxPieces"));
    }

    // Nothing has fewer pieces than two kings.
    let (status, body) = get(sampler, "/v1/puzzles/random?maxPieces=2").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "no_match");
}

#[test]
fn a_theme_with_no_candidates_matches_nothing() {
    let (_dir, sampler) = fixture_sampler();
    let fork = sampler.catalog.get("fork").expect("fork").id;

    // No position has two pieces and a fork, in either mode.
    for mode in [ThemesMode::All, ThemesMode::Any] {
        let filter = PuzzleFilter {
            include: vec![fork],
            mode,
            max_pieces: Some(2),
            ..Default::default()
        };
        assert!(sampler.random(&filter, 3).expect("sample").is_empty());
    }
}

#[tokio::test]
async fn health_reports_the_schema_it_serves() {
    let (_dir, sampler) = fixture_sampler();
    let (status, body) = get(sampler, "/health").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
    assert_eq!(body["schemaVersion"], body["expectedSchemaVersion"]);
}

#[tokio::test]
async fn themes_say_what_they_mean() {
    let (_dir, sampler) = fixture_sampler();
    let (_, body) = get(sampler, "/v1/themes").await;
    let fork = body["themes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|theme| theme["name"] == "fork")
        .expect("fork is in the fixture");
    assert!(
        fork["description"]
            .as_str()
            .unwrap()
            .contains("two or more")
    );
}

#[tokio::test]
async fn provenance_numbers_are_numbers() {
    let (_dir, sampler) = fixture_sampler();
    let (_, body) = get(sampler, "/v1/stats").await;
    assert_eq!(body["source"]["minPopularity"], 90);
    assert_eq!(body["source"]["minPlays"], 100);
    assert!(body["source"]["sourceRows"].is_number());
}
