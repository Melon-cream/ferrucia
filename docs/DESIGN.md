# Design — read before any UI change

Every UI change must satisfy this checklist without being asked. Each item maps to a
real user report.

## Icons & labels

- Icons are semantic. Settings = gear (never sun/moon — those read as theme toggle).
  All channels = log-list glyph, distinct from the hamburger/menu glyph.
- Icon-only buttons need `title` + `aria-label`. Uniform size (36px class) and a
  pressed/active state (`aria-pressed`, `.open`).
- Label casing: sentence case everywhere ("All channels", "Settings", "Queue").
  No `text-transform: uppercase`.
- Once an interaction is established (Enter to send, etc.), remove the
  explanatory line from the UI. Prefer empty-state hints in placeholders.

## Layout

- Sidebar is ONE surface: background on `#sidebar` itself (full column incl.
  empty areas), sections/lists transparent, rows colored only on hover/selected.
- Sidebar, composer, and all-channels pane are sticky/fixed — page scroll must
  never hide them. `html,body{height:100%;overflow:hidden}` pattern.
- Panes that list messages append incrementally (no full re-render → no flicker);
  preserve scroll position and selection.
- Popups (search etc.) keep their state (query, results, scroll) after a
  selection; close only via × / Esc / re-toggle.
- Mobile viewport: never size the app with `100vh` alone — it is the layout viewport and
  sits behind the URL bar and the on-screen keyboard. Use `100dvh` with a
  `visualViewport`-driven `--app-height` fallback, `viewport-fit=cover`, and
  `env(safe-area-inset-bottom)` padding on the composer.
- Message rows keep ONE layout at every width (time, nick, body columns). Do not
  re-flow them into two columns on mobile; only tighten the column widths.
- Adjacent log rows are separated by a faint hairline (`--line-faint`, ~72–78%
  opacity of the palette line color). One `.message + .message` rule covers
  message/message, message/event and event/message; the first row after a date
  separator stays unbordered, and mention highlight / copy-selection tints sit on
  top without fighting the line.
- After ANY layout/DOM change, re-audit every `@media (max-width: 768px)` rule
  against the current DOM: drawers overlapping, popovers hidden behind panes,
  input hidden behind keyboard, grid columns overflowing. Mobile is checked
  every round, not only when someone reports it.
- Related controls live together: status badges next to the network they
  describe; Connect/Disconnect is a state toggle.
- Topbar order: search, all channels, members, queue (i) with a pending-count
  badge, settings gear, then the channel options (three dots) at the far right.
  Queue, search and the channel menu are topbar popovers sharing one
  `openPopover` state: opening one closes the others and Settings / Members.
  Channel-scoped actions go into the three-dot menu (`channelMenuItems`), not new
  topbar buttons. Channel order is changed there with Move up / Move down and stored per
  network (`position`), not by drag and drop.

## Behavior

- Keyboard: Enter = PRIVMSG, Ctrl/Cmd+Enter = NOTICE, Shift+Enter = newline
  (which opens the multiline confirm view), modal Enter inserts newline
  (textarea), Esc cancels everywhere.
- Confirmation modals for sending pasted lines are EDITABLE textareas; line
  counts and the flood note recompute from the edited value; cancel restores
  the edited content to the input.
- Whitespace-only messages (spaces, U+3000, tabs) are sendable; only a truly
  empty string is rejected. `TrimStrings`/`ConvertEmptyStringsToNull` must
  exclude the content field.
- NOTICE messages are visually distinct from PRIVMSG: a faint blue row tint, a softer body color (upright, never italic), and the small `notice` label on the nick line, beside the nick — never under the timestamp (which made the row taller than a normal row) and never inside the body. The nick cell keeps its ellipsis, so a long nick does not push the body column.
- Colors come from the One Half Dark/Light palette via the CSS tokens at the top of `style.css`; do not add raw rgb values. Nick colors are a deterministic hash of the case-folded nick (`nickColorIndex`), so one user keeps one color in every channel.
- The accent matches the app icon (the hash glyph in `public/favicon.svg`, a teal-cyan gradient) instead of the One Half stock yellow. Accent codes: dark theme `rgb(87, 178, 192)` / `#57b2c0` (icon gradient core, `#57b2c0` → `#5daae8`); light theme `rgb(7, 106, 124)` / `#076a7c` — the same hue darkened from the icon color so accent text stays above 4.5 contrast on the light log background. Accent is a single token pair (`--accent` / `--accent-rgb`); change both together.
- Unread state is `{count, highlights}` per channel. A channel with unread
  highlights (own nick or a highlight word, `isHighlightedMessage`) gets a red
  badge and a bold red name. While the page is visible, a highlight in another
  channel shows a clickable toast below the topbar that jumps to it; Web Push
  stays the background path.
- Mentions are a main pane destination (`#mentions-view`), like the network
  page: selecting them replaces the log and composer, and the last chosen
  destination (a channel, a network, Mentions) wins. They are not a popup: no
  Close button, Esc does not close them, and Settings / Members / popovers open
  over them without removing them. The sidebar entry (`Mentions` with a count
  badge) sits at the very top of the sidebar, above Networks, and is marked
  `.active` while shown; clicking it again keeps the page. The list is derived,
  not stored: `collectMentions()` keeps every loaded message with a
  `highlightReason` (own-nick `@me` first, then the matching highlight word),
  newest first, capped at 30. Every row shows its channel name; a live line from
  a network whose channels are not loaded yet triggers `ensureNetworkChannels`
  so the name resolves. Clicking a row jumps to the message, which makes that
  channel the destination.
- Clicking a network row (anywhere except its Connect/Disconnect icon) makes
  that network the destination of the main pane, like selecting a channel: its
  page (`#network-view`) replaces the log and composer. It is not a popup — no
  Back button, Esc does not close it, and Settings / Members /
  popovers open over it without removing it. Selecting a channel (directly or by
  jumping from a row), another network or Mentions changes the destination. It looks like a
  channel: a `.log-pane` of the same `.message` rows and date separators (`fillLogPane` /
  `appendLogRow`), the visible-type filter, no header, and no composer (there is no single target).
  It merges the newest 50 history lines of each of that network's channels with live lines and
  events, oldest first, capped at 200; `exclude_from_all_logs` channels are left out as in the
  All channels pane. New lines are appended one row at a time, following the bottom only when the
  pane is already near it; the All channels pane uses the same order. Each row shows channel, nick, then message (`channel-tag` before the nick in the nick column, clickable to jump to the message). Channel lookups across networks go through `findChannel`.
- Settings, Members and the topbar popovers are mutually exclusive:
  opening one goes through `closePanels(keep)` / `setPopover`, so at most one is
  open. A new popup page adds its close function to `panelClosers`.
- The Settings notifications panel shows one state at a time (`readPushState` →
  `PUSH_VIEW`): not configured, unsupported, blocked, unavailable, off (Enable
  only) or on (Disable and Send test). Buttons that do not apply are hidden, not
  just disabled. User-facing text says "notifications"; `/api/push/*` and the
  service worker keep their names.
- Every message the client holds carries its `channel_id`: history rows from
  `GET /api/channels/{id}/messages` and live WebSocket lines both include it, and
  live lines also carry the stored message `id`. Jumps to a channel of another
  network go through `openChannelAt`, which loads that network's channels first.
- Date separators read `Today`, `Yesterday, YYYY-MM-DD`, then the month/day form.
- Log rows (messages and events) and All channels / network page rows show the
  time as `HH:MM` (`formatClock`) with a `title` of `YYYY-MM-DD HH:MM:SS`
  (`formatFullStamp`). Everything else that shows a time (copy format, Queue,
  search, Mentions) keeps `formatTime` with seconds.
- Copy mode highlights the message under the cursor (not the whole pane) and
  copies `<[HH:MM:SS] nick> text` by default.
- Flood defaults: burst 4, delay 1000 ms, queue 100 per network.
- Search results jump to the message; result rows keep the log position.

## Static assets

- The server hashes `public/{style.css,app.js,service-worker.js}` once at boot and
  every view gets `?v=<8 hex>` through the shared `asset_css` / `asset_js` /
  `asset_service_worker` view variables. The browser installs a new service
  worker because its script URL changed. Old URLs (`/style.css` without `?v=`)
  keep returning 200.
