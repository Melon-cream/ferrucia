# Changelog

## [0.1.3] - 2026-12-31

### Added

- `Visible` settings panel with per-type switches for notices and IRC state events
  (join, part, quit, nick, topic, mode), plus `All off` and `All on`. State events
  are hidden by default; messages are always shown. The setting is stored in the
  browser and migrates the previous toggle
- Channel ordering per network (`position` column and
  `PUT /api/networks/{network}/channel-order`), with `Move up` / `Move down` in the
  channel options menu

### Changed

- Clicking a network shows that network's lines in the same message-pane layout as
  a channel, with date separators, visible-type filtering and incremental live
  updates. Channel, nick and message appear in that order in both the network
  view and All channels, with the channel name clickable to jump to that channel

## [0.1.2] - 2026-12-25

### Added

- Serving under a reverse proxy path prefix with `APP_PATH_PREFIX` (for example
  `APP_PATH_PREFIX=/ferrucia` behind `handle_path`/`strip_prefix`). Assets, API
  calls, the WebSocket and Web Push links follow the prefix; when the variable is
  unset the application keeps serving at the root

### Fixed

- The application name defaults to Ferrucia when `APP_NAME` is not set, instead of
  the framework default

## [0.1.1] - 2026-12-25

### Added

- Server password (PASS) and SASL PLAIN login for networks. Passwords and SASL
  credentials are encrypted at rest, never returned by the API, and existing
  networks can be edited through a new network edit form
- CLI commands apply pending database migrations before running, so
  `token:generate` works on a fresh database before the first start

### Fixed

- The web client page is sent with `Cache-Control: no-cache` so browser tabs
  pick up a new deployment immediately instead of showing a stale title

## [0.1.0] - 2026-12-24

### Added

- Self-hosted web IRC client in a single Rust process, built on Laravel for Rust 0.4.
  The server keeps one connection to each IRC network and the browser talks to it over
  an Axum WebSocket; the UI is one MiniJinja view with vanilla JavaScript, HTML and CSS
  (no Node.js, npm, Inertia, React or Vite)
- Channels and network feeds: every message of a network is streamed live, All channels
  and network feeds list oldest first, and notices are shown as `-nick-` like the text log
- Mentions view collecting lines addressed to your nick and to configured highlight
  words, plus desktop notifications through Web Push (VAPID keys are generated on first
  start)
- Text logs written per `<network>/<channel>/<YYYY>/<YYYY-MM>.log` with a configurable
  path template, and `log:import` to bring in existing text logs, including
  The Lounge monthly layout; importing never sends anything and creates missing
  channels as joined
- Full-text search over imported and live messages (SQLite FTS5 trigram index), a
  lightweight fuzzy mode for short queries, and older channel history loaded on scroll
- Token authentication: the token is generated once by `token:generate`, stored only as
  a SHA-256 hash, and rotated with `token:rotate`; `APP_KEY` and VAPID keys are
  generated on first start and kept in files with mode 0600
- Flood control with a send queue, multi-line paste confirmation, snippets palette,
  UTF-8 and ISO-2022-JP decoding, and a responsive layout for phone and desktop
- Docker Compose setup (`docker/compose.yaml`) and GitHub Actions workflows: CI, a
  changelog-driven GitHub release, and GHCR image publishing on version tags
