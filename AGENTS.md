# Ferrucia — agent instructions

Ferrucia is a self-hosted web IRC client built on Laravel for Rust 0.4.
The UI is a single MiniJinja view with vanilla JS; realtime transport is
Axum WebSocket in the same process. The frontend uses no Node.js, npm,
Inertia, React, or Vite.

## Read first

- `CONTRIBUTING.md` — layout, running locally, build and test, code
  conventions, and the Laravel for Rust upgrade procedure. This is the
  authority for development rules.
- `docs/DESIGN.md` — must be read before any UI change. It collects past
  user reports as a recurrence-prevention checklist.
- `docs/configuration.md` — environment variables and notifications.

## Rules for agents

- Never guess Laravel for Rust APIs. Read the Markdown docs bundled with
  the installed `laravel-rust` version before using or changing a framework
  API; do not infer them from Laravel PHP or other Rust frameworks.
  There is no `.agents/skills/` directory in this repository — do not
  create or rely on one. Use the installed crate's own docs instead
  (for example `docs-path.mjs` under the `writing-laravel-rust-apps`
  skill in the agent's own environment, or the docs shipped inside the
  `laravel-rust` crate), and keep any agent-specific skills in the
  agent's own environment, not in this repository.
- Never connect to an external IRC network without the user's explicit
  permission. Tests run against a local IRC server only.
- Internal documents (requirements, spec, ADR, acceptance criteria) live
  in `.docs/`, which is not tracked by git. Do not put internal documents
  at the repository root.
- UI changes are not done until measured at 375, 320, and 1280 px widths
  (CDP: `scrollWidth === innerWidth`, element rectangles).

## Laravel for Rust references

When working in an area, consult the matching guide in the installed
`laravel-rust` docs rather than guessing:

- application structure, resource handlers, actions, Rust style:
  the crate's guides for routing, handlers, and application layout
- models, typed queries, relationships, forward-only migrations,
  schema builder, factories: `models.md`, `model-relationships.md`,
  `migrations.md`, `schema.md`, `queries.md`, `pagination.md`,
  `factories.md`, `database.md`
- typed request bodies (`Valid<T>`), query structs (`Query<T>`),
  authorization hooks, custom rules: `validation.md`, `requests.md`
- authentication, `#[policy]` structs, permission checks:
  `authentication.md`, `authorization.md`, `passwords.md`,
  `verification.md`, `social-login.md`
- queued jobs, durable workflows, events, listeners, scheduled tasks:
  `queues.md`, `workflows.md`, `events.md`, `scheduling.md`, `tasks.md`
- feature tests, database/factory/seeder setup, subsystem fakes:
  `testing.md` and the Testing section of the relevant subsystem guide
- upgrading `laravel-rust`: read `docs/upgrade.md` in the new version's
  crate, check `src/app.rs`, `src/http/handlers/`, `src/models/`,
  `src/config/` (macros), and `src/testing.rs`, then raise the version
  and get `cargo build` and `cargo test` green before merging

`inertia-frontend` is scaffold leftover. This product does not use it,
and there is no Inertia client in this repository.
