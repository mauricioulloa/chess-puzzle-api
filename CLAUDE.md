# CLAUDE.md

Development standards for `chess-puzzle-api`: an HTTP and MCP API in Rust
(edition 2024, axum, rusqlite, rmcp) serving Lichess puzzles. Deployed on
Fly.io.

Code, comments, public documentation and commits are written in English.

## Commands

```bash
cargo fmt --all                                   # format
cargo clippy --all-targets --all-features         # lint (CI uses -D warnings)
cargo test --all-features                         # unit + integration tests
cargo run -- import --output data/puzzles.db      # build the local database
cargo run -- serve                                # run the API
```

A change is not done until the first three pass with no warnings. CI
(`.github/workflows/ci.yml`) runs exactly those with `RUSTFLAGS=-D warnings`,
plus a `docker build`.

## Layout

| Path | Responsibility |
| --- | --- |
| `src/main.rs` | Thin CLI (clap). Parses arguments and delegates, nothing else. |
| `src/lib.rs` | Logic lives in the library so `tests/` can exercise it directly. |
| `src/api/` | Routes, handlers, query parameters, models, errors and the OpenAPI docs. |
| `src/db/` | SQL schema, indexes, connection pool and the `meta` table. |
| `src/import/` | Downloading, parsing and loading the Lichess dump. |
| `src/auth/` | API keys, rate limiting and middleware. |
| `src/mcp.rs` | The same operations as the API, exposed as MCP tools. |
| `src/chess.rs` | Chess logic (FEN, moves) on top of `shakmaty`. |
| `tests/` | Integration tests, one per surface (`api`, `mcp`, `auth`, `import`, `openapi`). |

Dependencies point downwards: `api`/`mcp` → `db`/`chess`. Domain modules know
nothing about axum or HTTP.

## Clean code principles

**Names that explain.** A name says what something is or does, in the
language of the domain (`puzzle`, `theme`, `rating band`, `solver_color`). No
`data`, `info`, `tmp`, `helper` or cryptic abbreviations. Booleans read as
statements (`is_timeout`, `has_solution`).

**Small functions with one responsibility.** If a function needs comments to
separate its "parts", each part is a function. Prefer early returns (`?`,
`let ... else`) to nested `if`s.

**One level of abstraction per function.** A handler validates, calls the
domain and translates the result; it does not build SQL or compute moves.

**No duplicated knowledge.** A rule (the level bands, the `count` limits, the
schema version) is defined in one place and referenced. Three similar lines
are fine; a duplicated business rule is not.

**No dead code.** No commented-out code, no `TODO` without context, no unused
dependencies. The history is in git.

**The simplest change that works.** No abstractions, traits or parameters
"just in case". Generalise when the second real case arrives.

**Leave it better than you found it**, but within the scope of the change:
large refactors go in their own commit.

## Rust

### Types

- Model the domain with types, not loose strings and integers. A value with
  rules (a valid theme, a rating, an id) deserves a newtype or an enum, and is
  validated once, when it is built: *parse, don't validate*.
- Make invalid states unrepresentable: enums carrying data rather than several
  `Option`s that must be combined in a particular way.
- Parameter structs instead of functions with more than 3–4 arguments (see
  `import::load::Filters`).
- `pub` only what another module needs. Private or `pub(crate)` by default.

### Errors

- `anyhow::Result` in the application (import, CLI, server start-up), with
  `.context(...)` / `.with_context(|| ...)` saying what was being done:
  `"opening database {path}"`, not `"error"`.
- At the HTTP boundary every error becomes an `ApiError`
  (`src/api/errors.rs`). Each variant has a status, a stable code
  (`bad_request`, `no_match`…), a plain-language message and, when useful, a
  `hint` saying how to fix it.
- Errors whose variants the caller needs to tell apart → their own enum
  (`thiserror`). If nobody tells them apart, `anyhow` is enough.
- Invalid input is an explicit `400`, never a silent empty result. Unknown
  parameters are rejected.
- **No `unwrap()` in production code.** `expect("...")` only for invariants
  that truly cannot fail (a poisoned mutex, a constant that parses), and the
  message names the invariant. In tests, `unwrap` and `expect` are fine.
- Never `unsafe`.

### Ownership and performance

- Take `&str`, `&[T]` and `&Path` as parameters; return owned types.
- Don't clone to "appease the borrow checker": rethink the structure first.
  `Arc` for state shared between handlers.
- No blocking work (SQLite, heavy CPU) directly in an async handler:
  `tokio::task::spawn_blocking`.
- Optimise only with a measurement in hand, and put the number in the commit.

### SQL and data

- Always bound parameters (`?1`, `?2`); never `format!` user data into SQL.
- The schema lives in `src/db/schema.sql` and `indexes.sql`. A schema change
  bumps `SCHEMA_VERSION` and requires rebuilding the database.
- Potentially expensive queries have a time limit (`QUERY_TIMEOUT`) and end in
  `ApiError::Timeout` rather than hanging the service.

### Async and the server

- Application state lives in structs passed via `State`, not in globals.
- Log with `tracing` (`info!`, `warn!`, structured fields). No `println!` in
  the server. Never log API keys or sensitive data.

### Style

- `rustfmt` with no custom configuration decides the formatting.
- Clippy with no warnings. An `#[allow(...)]` only with a comment explaining
  why the lint does not apply.
- Imports grouped: `std`, external crates, `crate`. No globs (`use foo::*`)
  except `use super::*;` in `mod tests`.

## Comments and documentation

- Comment the **why**, not the what. The code already says what it does; the
  comment explains the decision, the measured limit or the trap it avoids (see
  the comments in `ApiError::into_response`).
- `//!` at the top of every module saying what it is for. `///` on everything
  `pub` that is not obvious from its name.
- Fields of models exposed by the API carry `///`: `utoipa` uses them to
  generate `openapi.json`.
- A change to the public contract updates `README.md`, `openapi.json` and the
  MCP tool descriptions in the same commit. `tests/openapi.rs` checks the spec
  is up to date.

## Tests

- Unit tests in the same file (`#[cfg(test)] mod tests`) for pure logic.
- Integration tests in `tests/`, one per public surface, using the database
  built from `tests/fixtures/puzzles_sample.csv` (`tests/common/mod.rs`). No
  network, no files outside a `TempDir`.
- A bug is fixed with a test that fails first.
- Names describe behaviour: `unknown_theme_is_bad_request`, not
  `test_themes_2`.
- One test, one idea. Arrange / act / assert, no conditional logic.
- A change touching HTTP is also tested over MCP when the operation exists in
  both.

## Public API

- Routes are versioned under `/v1`. A breaking change is `/v2`, not a surprise
  in `/v1`.
- Query parameters and JSON fields in `camelCase`; in Rust, `snake_case` with
  `#[serde(rename_all = "camelCase")]`.
- `fen` is the position **before** the opponent's move; `positionFen` is the
  one the player solves. Do not change that contract.

## Commits

- [Conventional Commits](https://www.conventionalcommits.org): `feat:`,
  `fix:`, `docs:`, `test:`, `refactor:`, `perf:`, `chore:`.
- The subject is lowercase and describes the outcome
  (`fix: time-limit only the exact path, not cold index scans`).
- The body explains why and, if there are numbers, where they came from.
- One commit, one idea. Formatting and refactors separate from behaviour
  changes.

## Never committed

`OPERATING.md` (the production runbook), `*.db` databases, `*.csv.zst` dumps,
`/data` and `.env`. They are already in `.gitignore`: do not describe the live
infrastructure in public files.
