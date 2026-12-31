const scriptTag = document.querySelector('script[src*="app.js"]');
const scriptUrl = scriptTag ? new URL(scriptTag.src, window.location.href) : null;
const assetVersion = scriptUrl ? scriptUrl.searchParams.get("v") : null;
// The path a reverse proxy serves the app under ("" at the root); app paths below are unprefixed.
const basePath = (scriptTag && scriptTag.dataset.basePath) || "";
const serviceWorkerUrl = (scriptTag && scriptTag.dataset.serviceWorker) || `${basePath}/service-worker.js`;

function appPathOf(pathname) {
    return basePath && pathname.startsWith(`${basePath}/`) ? pathname.slice(basePath.length) : pathname;
}

const HIDABLE_LOG_TYPES = ["notice", "join", "part", "quit", "nick", "topic", "mode"];
const STATE_EVENTS = ["join", "part", "quit", "nick", "topic", "mode"];
const LOG_TYPES_KEY = "irc_hidden_log_types";
const LEGACY_SHOW_EVENTS_KEY = "irc_show_events";

function loadHiddenLogTypes() {
    try {
        const stored = JSON.parse(localStorage.getItem(LOG_TYPES_KEY));
        if (Array.isArray(stored)) return new Set(stored.filter((type) => HIDABLE_LOG_TYPES.includes(type)));
    } catch (error) {}
    const hidden = new Set(localStorage.getItem(LEGACY_SHOW_EVENTS_KEY) === "true" ? [] : STATE_EVENTS);
    localStorage.setItem(LOG_TYPES_KEY, JSON.stringify(Array.from(hidden)));
    localStorage.removeItem(LEGACY_SHOW_EVENTS_KEY);
    return hidden;
}

const state = {
    token: localStorage.getItem("irc_token") || "",
    tokenSaved: Boolean(localStorage.getItem("irc_token") || ""),
    networks: [],
    networkStatus: new Map(),
    networkEditId: null,
    networkDrafts: new Map(),
    socketStatus: "offline",
    channels: [],
    activeChannelId: null,
    messages: new Map(),
    // Older-history paging of the active channel; selectChannel replaces it.
    history: { channelId: null, loading: false, exhausted: false, generation: 0 },
    unread: new Map(),
    events: new Map(),
    recentEvents: [],
    showAllLog: false,
    socket: null,
    socketReady: false,
    socketAttempt: 0,
    floodDelayMs: 1000,
    copyIncludeTimestamp: true,
    hiddenLogTypes: loadHiddenLogTypes(),
    pushConfigured: false,
    pushPublicKey: null,
    pasteReturnFocus: null,
    copyMode: false,
    copyDragging: false,
    copySelectedIds: new Set(),
    copyHoverId: null,
    copyMessages: new Map(),
    snippets: [],
    pluginDirectory: null,
    theme: localStorage.getItem("irc_theme") || "auto",
    settingsOpen: false,
    membersOpen: false,
    mentionsOpen: false,
    networkPageId: null,
    networkLog: { networkId: null, generation: 0, loaded: false, messages: [] },
    networkChannels: new Map(),
    members: new Map(),
    openPopover: null,
    searchQuery: "",
    searchResults: [],
    searchStatusText: "",
    floodQueueLength: 0,
    floodEstimatedTime: null,
    highlightWords: [],
    allLogHeight: Number(localStorage.getItem("irc_all_log_height")) || 180,
    pasteMode: "paste",
    ownNicks: new Set(),
    baseTitle: document.title,
    systemLight: window.matchMedia ? window.matchMedia("(prefers-color-scheme: light)") : null,
};

const els = {
    loginSubmit: document.getElementById("login-submit"),
    loginError: document.getElementById("login-error"),
    tokenInput: document.getElementById("token-input"),
    tokenSave: document.getElementById("token-save"),
    tokenFormWrap: document.getElementById("token-form-wrap"),
    tokenSavedWrap: document.getElementById("token-saved-wrap"),
    tokenChange: document.getElementById("token-change"),
    tokenForget: document.getElementById("token-forget"),
    settingsGrid: document.getElementById("settings-grid"),
    settingsLocked: document.getElementById("settings-locked"),
    copyTimestampToggle: document.getElementById("copy-timestamp-toggle"),
    logTypeToggles: Array.from(document.querySelectorAll("input[data-log-type]")),
    logTypesAllOff: document.getElementById("log-types-all-off"),
    logTypesAllOn: document.getElementById("log-types-all-on"),
    networkList: document.getElementById("network-list"),
    networkForm: document.getElementById("network-form"),
    channelList: document.getElementById("channel-list"),
    mentionList: document.getElementById("mention-list"),
    mentionsOpen: document.getElementById("mentions-open"),
    mentionCount: document.getElementById("mention-count"),
    mentionsView: document.getElementById("mentions-view"),
    networkView: document.getElementById("network-view"),
    networkLogPane: document.getElementById("network-log-pane"),
    joinForm: document.getElementById("join-form"),
    floodSummary: document.getElementById("flood-summary"),
    logPane: document.getElementById("log-pane"),
    jumpLatest: document.getElementById("jump-latest"),
    sendForm: document.getElementById("send-form"),
    messageInput: document.getElementById("message-input"),
    sendError: document.getElementById("send-error"),
    menuToggle: document.getElementById("menu-toggle"),
    sidebar: document.getElementById("sidebar"),
    conversation: document.getElementById("conversation"),
    allLogToggle: document.getElementById("all-log-toggle"),
    allLogPane: document.getElementById("all-log-pane"),
    allLogList: document.getElementById("all-log-list"),
    floodItems: document.getElementById("flood-items"),
    searchForm: document.getElementById("search-form"),
    searchStatus: document.getElementById("search-status"),
    searchResults: document.getElementById("search-results"),
    searchToggle: document.getElementById("search-toggle"),
    searchPopover: document.getElementById("search-popover"),
    searchClose: document.getElementById("search-close"),
    infoToggle: document.getElementById("info-toggle"),
    infoBadge: document.getElementById("info-badge"),
    infoPopover: document.getElementById("info-popover"),
    infoClose: document.getElementById("info-close"),
    channelMenuToggle: document.getElementById("channel-menu-toggle"),
    channelMenu: document.getElementById("channel-menu"),
    channelMenuTitle: document.getElementById("channel-menu-title"),
    channelMenuItems: document.getElementById("channel-menu-items"),
    pushStatus: document.getElementById("push-status"),
    pushActions: document.getElementById("push-actions"),
    pushEnable: document.getElementById("push-enable"),
    pushDisable: document.getElementById("push-disable"),
    pushTest: document.getElementById("push-test"),
    pushError: document.getElementById("push-error"),
    pasteModal: document.getElementById("paste-modal"),
    networkModal: document.getElementById("network-modal"),
    networkEditForm: document.getElementById("network-edit-form"),
    networkEditClear: document.getElementById("network-edit-clear"),
    networkEditCancel: document.getElementById("network-edit-cancel"),
    pasteSummary: document.getElementById("paste-summary"),
    pastePreview: document.getElementById("paste-preview"),
    pasteSplitNote: document.getElementById("paste-split-note"),
    pasteFloodNote: document.getElementById("paste-flood-note"),
    pasteSend: document.getElementById("paste-send"),
    pasteNotice: document.getElementById("paste-notice"),
    pasteCancel: document.getElementById("paste-cancel"),
    copyModal: document.getElementById("copy-modal"),
    copyFallback: document.getElementById("copy-fallback"),
    copyClose: document.getElementById("copy-close"),
    toast: document.getElementById("toast"),
    themeAuto: document.getElementById("theme-auto"),
    themeDark: document.getElementById("theme-dark"),
    themeLight: document.getElementById("theme-light"),
    settingsToggle: document.getElementById("settings-toggle"),
    membersToggle: document.getElementById("members-toggle"),
    membersView: document.getElementById("members-view"),
    membersClose: document.getElementById("members-close"),
    membersChannel: document.getElementById("members-channel"),
    membersList: document.getElementById("members-list"),
    settingsView: document.getElementById("settings-view"),
    settingsClose: document.getElementById("settings-close"),
    highlightList: document.getElementById("highlight-list"),
    highlightForm: document.getElementById("highlight-form"),
    copyModeBadge: document.getElementById("copy-mode-badge"),
    allLogResizer: document.getElementById("all-log-resizer"),
    snippetList: document.getElementById("snippet-list"),
    snippetForm: document.getElementById("snippet-form"),
    snippetModal: document.getElementById("snippet-modal"),
    snippetPalette: document.getElementById("snippet-palette"),
    snippetPaletteClose: document.getElementById("snippet-palette-close"),
};

function normalizeTheme(theme) {
    if (theme === "light" || theme === "dark") return theme;
    return "auto";
}

function resolvedTheme() {
    if (state.theme === "light") return "light";
    if (state.theme === "dark") return "dark";
    return state.systemLight && state.systemLight.matches ? "light" : "dark";
}

function applyTheme(theme) {
    state.theme = normalizeTheme(theme);
    localStorage.setItem("irc_theme", state.theme);
    document.body.dataset.theme = resolvedTheme();
    for (const [key, button] of [["auto", els.themeAuto], ["dark", els.themeDark], ["light", els.themeLight]]) {
        if (button) button.setAttribute("aria-pressed", String(state.theme === key));
    }
}

applyTheme(state.theme);

document.documentElement.dataset.assetVersion = assetVersion || "dev";

// Mobile browsers size 100vh to the layout viewport, so the composer ends up behind the URL bar
// or the on-screen keyboard. Track the visual viewport instead and expose it as --app-height, plus
// --topbar-height so the mobile drawer content starts below the topbar that stays above it.
function syncAppHeight() {
    const viewport = window.visualViewport;
    const height = viewport ? viewport.height : window.innerHeight;
    if (!height) return;
    document.documentElement.style.setProperty("--app-height", `${Math.round(height)}px`);
    const topbar = document.querySelector(".topbar");
    if (topbar) document.documentElement.style.setProperty("--topbar-height", `${topbar.offsetHeight}px`);
}

syncAppHeight();
if (window.visualViewport) {
    window.visualViewport.addEventListener("resize", syncAppHeight);
    window.visualViewport.addEventListener("scroll", syncAppHeight);
}
window.addEventListener("orientationchange", () => setTimeout(syncAppHeight, 120));
window.addEventListener("resize", syncAppHeight);
if (state.systemLight) {
    const onSystemThemeChange = () => {
        if (state.theme === "auto") document.body.dataset.theme = resolvedTheme();
    };
    if (typeof state.systemLight.addEventListener === "function") {
        state.systemLight.addEventListener("change", onSystemThemeChange);
    } else if (typeof state.systemLight.addListener === "function") {
        state.systemLight.addListener(onSystemThemeChange);
    }
}

async function api(path, options = {}) {
    const headers = Object.assign(
        { "Content-Type": "application/json", Accept: "application/json" },
        options.headers || {},
    );
    if (state.token) headers.Authorization = `Bearer ${state.token}`;

    const response = await fetch(basePath + path, Object.assign({}, options, { headers }));
    const payload = await response.json().catch(() => ({}));
    if (!response.ok) {
        const error = new Error(payload && payload.error ? payload.error.message : `request failed (${response.status})`);
        if (payload && payload.error && payload.error.code) error.code = payload.error.code;
        throw error;
    }
    return payload;
}

function escapeText(value) {
    return String(value == null ? "" : value);
}

function rememberMessage(message) {
    if (message && message.id != null) {
        state.copyMessages.set(String(message.id), message);
    }
}

const NICK_COLOR_COUNT = 7;

// FNV-1a over the case-folded nick so a user keeps one color in every channel and after reload.
function nickColorIndex(nick) {
    let hash = 0x811c9dc5;
    for (const char of String(nick || "").toLowerCase()) {
        hash ^= char.codePointAt(0);
        hash = Math.imul(hash, 0x01000193) >>> 0;
    }
    return hash % NICK_COLOR_COUNT;
}

function isNotice(message) {
    return String(message.message_type || "").toLowerCase() === "notice";
}

// The same nick framing as the text log: `<nick>` for a message, `-nick-` for a NOTICE.
function framedNick(message) {
    const sender = message.sender || "";
    return isNotice(message) ? `-${sender}-` : `<${sender}>`;
}

function createMessageRow(message) {
    rememberMessage(message);
    const row = document.createElement("div");
    const highlighted = isHighlightedMessage(message);
    row.className = "message"
        + (message.is_outgoing ? " outgoing" : "")
        + (highlighted ? " highlighted" : "");
    row.dataset.channelId = String(message.channel_id || state.activeChannelId || "");
    if (message.id != null) row.dataset.messageId = String(message.id);

    const time = document.createElement("span");
    time.className = "time";
    const stamp = document.createElement("span");
    stamp.textContent = formatClock(message.timestamp);
    time.title = formatFullStamp(message.timestamp);
    time.append(stamp);

    const nick = document.createElement("span");
    nick.className = "nick";
    const nickName = document.createElement("span");
    nickName.className = `nick-name nick-c${nickColorIndex(message.sender)}`;
    nickName.textContent = framedNick(message);
    nick.append(nickName);
    if (isNotice(message)) row.classList.add("notice");

    const body = document.createElement("span");
    body.className = "content";
    appendLinkedText(body, escapeText(message.content));

    row.append(time, nick, body);
    return row;
}

const URL_PATTERN = /https?:\/\/[^\s<>"']+/g;

function appendLinkedText(container, text) {
    const value = String(text == null ? "" : text);
    let last = 0;
    for (const match of value.matchAll(URL_PATTERN)) {
        const index = match.index;
        let url = match[0];
        let trailing = "";
        while (/[.,;:!?)\]]$/.test(url) && url.length > 0) {
            trailing = url.slice(-1) + trailing;
            url = url.slice(0, -1);
        }
        if (index > last) container.append(document.createTextNode(value.slice(last, index)));
        if (url.length > 0) {
            const anchor = document.createElement("a");
            anchor.href = url;
            anchor.textContent = url;
            anchor.target = "_blank";
            anchor.rel = "noopener noreferrer";
            container.append(anchor);
        }
        if (trailing) container.append(document.createTextNode(trailing));
        last = index + match[0].length;
    }
    if (last < value.length) container.append(document.createTextNode(value.slice(last)));
}

function escapeRegExp(value) {
    return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function containsWord(haystack, needle) {
    const lowerHaystack = String(haystack).toLowerCase();
    const lowerNeedle = String(needle).toLowerCase();
    if (!lowerNeedle) return false;
    const boundary = "[^a-z0-9_]";
    const pattern = new RegExp(`(^|${boundary})${escapeRegExp(lowerNeedle)}(${boundary}|$)`, "i");
    return pattern.test(lowerHaystack);
}

function highlightWordMatches(word, content) {
    if (!word || !word.word) return false;
    if (word.is_regex) {
        try {
            return new RegExp(word.word, "i").test(content);
        } catch (_error) {
            return false;
        }
    }
    return String(content).toLowerCase().includes(String(word.word).toLowerCase());
}

// null, { kind: "mention", nick } or { kind: "word", word }: own-nick mentions win over words.
function highlightReason(message) {
    if (!message || message.is_outgoing || message.kind === "event") return null;
    const content = String(message.content || "");
    for (const nick of state.ownNicks) {
        if (containsWord(content, nick)) return { kind: "mention", nick };
    }
    for (const word of state.highlightWords) {
        if (word.is_enabled === false) continue;
        if (highlightWordMatches(word, content)) return { kind: "word", word: word.word };
    }
    return null;
}

function isHighlightedMessage(message) {
    return highlightReason(message) !== null;
}

const MENTION_LIMIT = 30;

function collectMentions() {
    const mentions = [];
    for (const messages of state.messages.values()) {
        for (const message of messages) {
            const reason = highlightReason(message);
            if (reason) mentions.push({ message, reason });
        }
    }
    mentions.sort((left, right) => String(right.message.timestamp || "").localeCompare(String(left.message.timestamp || "")));
    return mentions.slice(0, MENTION_LIMIT);
}

function renderMentions() {
    els.mentionList.textContent = "";
    const mentions = collectMentions();
    els.mentionCount.hidden = mentions.length === 0;
    els.mentionCount.textContent = mentions.length >= MENTION_LIMIT ? `${MENTION_LIMIT}+` : String(mentions.length);
    if (mentions.length === 0) {
        const empty = document.createElement("li");
        empty.className = "muted mention-empty";
        empty.textContent = "No mentions yet.";
        els.mentionList.append(empty);
        return;
    }
    for (const { message, reason } of mentions) {
        const item = document.createElement("li");
        const button = document.createElement("button");
        button.type = "button";
        button.className = "ghost mention-button";

        const meta = document.createElement("span");
        meta.className = "mention-meta";
        const channel = document.createElement("span");
        channel.className = "mention-channel";
        channel.textContent = channelNameOf(message);
        const tag = document.createElement("span");
        tag.className = `mention-tag ${reason.kind}`;
        tag.textContent = reason.kind === "mention" ? "@me" : reason.word;
        const time = document.createElement("span");
        time.className = "mention-time";
        time.textContent = formatTime(message.timestamp);
        meta.append(channel, tag, time);

        const text = document.createElement("span");
        text.className = "mention-text";
        text.textContent = `<${message.sender || ""}> ${message.content || ""}`;

        button.append(meta, text);
        button.addEventListener("click", () => {
            openChannelAt(message.channel_id, message.id).catch((error) => showSendError(sendErrorText(error)));
        });
        item.append(button);
        els.mentionList.append(item);
    }
}

function toDate(timestamp) {
    if (!timestamp) return null;
    const date = new Date(timestamp);
    return Number.isNaN(date.getTime()) ? null : date;
}

function formatTime(timestamp) {
    const date = toDate(timestamp);
    return date ? date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false }) : "";
}

function formatClock(timestamp) {
    const date = toDate(timestamp);
    return date ? date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false }) : "";
}

// sv-SE renders ISO-like YYYY-MM-DD and 24h HH:MM:SS regardless of the browser locale.
function formatFullStamp(timestamp) {
    const date = toDate(timestamp);
    return date ? `${date.toLocaleDateString("sv-SE")} ${date.toLocaleTimeString("sv-SE")}` : "";
}

function dateKey(timestamp) {
    const date = toDate(timestamp);
    return date ? date.toLocaleDateString("sv-SE") : "";
}

function dateLabel(timestamp, now = new Date()) {
    const key = dateKey(timestamp);
    const yesterday = new Date(now);
    yesterday.setDate(yesterday.getDate() - 1);
    if (key === dateKey(now)) return "Today";
    if (key === dateKey(yesterday)) return `Yesterday, ${key}`;
    return new Date(timestamp).toLocaleDateString(undefined, { month: "long", day: "numeric" });
}

function createDateSeparator(timestamp) {
    const row = document.createElement("div");
    row.className = "date-separator";
    row.dataset.dateKey = dateKey(timestamp);
    row.textContent = dateLabel(timestamp);
    return row;
}

const CONNECT_ICON = '<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">'
    + '<path d="M6.5 9.5 9.5 6.5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>'
    + '<path d="M7.3 4.2 8.6 2.9a2.6 2.6 0 0 1 3.7 3.7l-1.4 1.4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>'
    + '<path d="M8.7 11.8 7.4 13.1a2.6 2.6 0 0 1-3.7-3.7l1.4-1.4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>'
    + '</svg>';
const LEAVE_ICON = '<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">'
    + '<path d="M9 4H4.6A1.6 1.6 0 0 0 3 5.6v4.8A1.6 1.6 0 0 0 4.6 12H9" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>'
    + '<path d="M7.4 8h6.2M11.2 5.4 13.8 8l-2.6 2.6" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>'
    + '</svg>';

const DISCONNECT_ICON = '<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">'
    + '<path d="M6.6 9.4 5.2 10.8a2.6 2.6 0 0 1-3.7-3.7l1.7-1.7" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>'
    + '<path d="M9.4 6.6 10.8 5.2a2.6 2.6 0 0 1 3.7 3.7l-1.7 1.7" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>'
    + '<path d="M2.5 2.5l11 11" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>'
    + '</svg>';

const EDIT_ICON = '<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">'
    + '<path d="M3 13l.7-2.8 7.1-7.1a1.3 1.3 0 0 1 1.9 0l.2.2a1.3 1.3 0 0 1 0 1.9l-7.1 7.1L3 13z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/>'
    + '<path d="M9.6 4.3l2.1 2.1" fill="none" stroke="currentColor" stroke-width="1.4"/>'
    + '</svg>';

function renderNetworks() {
    els.networkList.textContent = "";
    for (const network of state.networks) {
        const item = document.createElement("li");
        item.className = "network-item";

        const label = document.createElement("span");
        label.className = "network-name";
        label.textContent = network.name;
        label.setAttribute("role", "button");
        label.tabIndex = 0;
        label.setAttribute("aria-label", `Open ${network.name} channels`);
        label.addEventListener("keydown", (event) => {
            if (event.key !== "Enter" && event.key !== " ") return;
            event.preventDefault();
            openNetworkFromSidebar(network.id);
        });
        item.classList.toggle("active", state.networkPageId === network.id);
        item.addEventListener("click", (event) => {
            if (event.target.closest(".network-action")) return;
            openNetworkFromSidebar(network.id);
        });

        const currentStatus = state.networkStatus.get(network.id) || network.status || "disconnected";
        const status = networkStatusLabel(currentStatus);
        const badge = document.createElement("span");
        badge.className = "status";
        badge.dataset.state = status.toLowerCase();
        badge.textContent = status;

        const active = status === "Online" || status === "Connecting" || status === "Reconnecting";
        const connect = document.createElement("button");
        connect.type = "button";
        connect.className = "ghost icon-button network-action";
        const actionLabel = active ? "Disconnect" : "Connect";
        connect.title = actionLabel;
        connect.setAttribute("aria-label", `${actionLabel} ${network.name}`);
        connect.innerHTML = active ? DISCONNECT_ICON : CONNECT_ICON;
        connect.addEventListener("click", async () => {
            try {
                if (active) {
                    await api(`/api/networks/${network.id}/disconnect`, { method: "POST" });
                    state.networkStatus.set(network.id, "disconnected");
                } else {
                    const payload = await api(`/api/networks/${network.id}/connect`, { method: "POST" });
                    if (payload && payload.data && payload.data.status) {
                        state.networkStatus.set(network.id, payload.data.status);
                    }
                }
                await refreshNetworks();
            } catch (error) {
                showSendError(sendErrorText(error));
            }
        });
        const edit = document.createElement("button");
        edit.type = "button";
        edit.className = "ghost icon-button network-action";
        edit.dataset.editNetwork = String(network.id);
        edit.title = "Edit network";
        edit.setAttribute("aria-label", `Edit ${network.name}`);
        edit.innerHTML = EDIT_ICON;
        edit.addEventListener("click", () => openNetworkEditor(network));

        item.append(label, badge, edit, connect);
        els.networkList.append(item);
    }
}

// state.unread: channelId -> { count, highlights }; highlights counts the unread rows that
// isHighlightedMessage matched, so the badge and the foreground notification share one rule.
function unreadOf(channelId) {
    return state.unread.get(channelId) || { count: 0, highlights: 0 };
}

function bumpUnread(channelId, highlighted) {
    const unread = unreadOf(channelId);
    state.unread.set(channelId, { count: unread.count + 1, highlights: unread.highlights + (highlighted ? 1 : 0) });
}

function updateTitle() {
    let total = 0;
    for (const unread of state.unread.values()) total += unread.count;
    if (total > 0) {
        const active = activeChannel();
        const label = active ? active.name : state.baseTitle;
        document.title = `(${total}) ${label}`;
    } else {
        document.title = state.baseTitle;
    }
}

function renderChannels() {
    els.channelList.textContent = "";
    for (const channel of state.channels) {
        const item = document.createElement("li");
        const unread = unreadOf(channel.id);
        item.className = channel.id === state.activeChannelId ? "active" : "";
        item.classList.toggle("has-highlight", unread.highlights > 0);

        const button = document.createElement("button");
        button.type = "button";
        button.className = "ghost channel-button";
        const name = document.createElement("span");
        name.className = "channel-name";
        name.textContent = channel.name;
        button.append(name);

        const badge = document.createElement("span");
        badge.className = unread.highlights > 0 ? "badge highlight" : "badge";
        badge.textContent = String(unread.count);
        badge.hidden = unread.count === 0;
        if (unread.highlights > 0) badge.title = `${unread.highlights} highlight(s)`;

        button.append(badge);
        button.addEventListener("click", () => selectChannel(channel.id));

        const leave = document.createElement("button");
        leave.type = "button";
        leave.className = "ghost icon-button row-action leave-channel";
        leave.title = `Leave ${channel.name}`;
        leave.setAttribute("aria-label", `Leave ${channel.name}`);
        leave.innerHTML = LEAVE_ICON;
        leave.addEventListener("click", (event) => {
            event.stopPropagation();
            leaveChannel(channel).catch((error) => showSendError(sendErrorText(error)));
        });

        item.append(button, leave);
        els.channelList.append(item);
    }
    els.channelMenuToggle.disabled = activeChannel() == null;
    if (state.openPopover === "channelMenu") renderChannelMenu();
    updateTitle();
}

function activeChannel() {
    return state.channels.find((channel) => channel.id === state.activeChannelId) || null;
}

function createEventRow(event) {
    const row = document.createElement("div");
    row.className = "message event";

    const time = document.createElement("span");
    time.className = "time";
    time.textContent = formatClock(event.timestamp);
    time.title = formatFullStamp(event.timestamp);

    const text = document.createElement("span");
    text.className = "content";
    text.textContent = describeEvent(event);

    row.append(time, text);
    return row;
}

function describeEvent(event) {
    const nick = event.nick || "";
    const channel = event.channel || "";
    switch (event.event) {
        case "join":
            return `${nick} joined ${channel}`;
        case "part":
            return `${nick} left ${channel}`;
        case "quit":
            return `${nick} quit`;
        case "nick":
            return `${nick} changed nick`;
        case "topic":
            return `${nick} changed the topic of ${channel}`;
        case "mode":
            return `${nick} set mode on ${channel}`;
        default:
            return `${event.event} ${nick} ${channel}`;
    }
}

function logTypeOf(entry) {
    if (entry.kind === "event") return entry.event;
    return isNotice(entry) ? "notice" : "privmsg";
}

function isShownEntry(entry) {
    const type = logTypeOf(entry);
    return type === "privmsg" || !state.hiddenLogTypes.has(type);
}

function timelineFor(channelId) {
    const messages = state.messages.get(channelId) || [];
    const events = state.events.get(channelId) || [];
    const merged = messages.concat(events.map((event) => Object.assign({ kind: "event" }, event)));
    merged.sort(byTimestamp);
    return merged;
}

function byTimestamp(left, right) {
    return String(left.timestamp || "").localeCompare(String(right.timestamp || ""));
}

function createLogRow(entry) {
    if (entry.kind === "event") return createEventRow(entry);
    const row = createMessageRow(entry);
    if (entry.synthetic) row.dataset.synthetic = "1";
    return row;
}

function fillLogPane(pane, entries, createRow) {
    pane.textContent = "";
    let lastDate = "";
    for (const entry of entries) {
        if (!isShownEntry(entry)) continue;
        const key = dateKey(entry.timestamp);
        if (key && key !== lastDate) {
            pane.append(createDateSeparator(entry.timestamp));
            lastDate = key;
        }
        pane.append(createRow(entry));
    }
}

function appendLogRow(pane, entry, row) {
    const follow = feedNearBottom(pane);
    const separators = pane.querySelectorAll(".date-separator");
    const lastKey = separators.length > 0 ? separators[separators.length - 1].dataset.dateKey : "";
    const key = dateKey(entry.timestamp);
    if (key && key !== lastKey) pane.append(createDateSeparator(entry.timestamp));
    pane.append(row);
    if (follow) pane.scrollTop = pane.scrollHeight;
    return follow;
}

function renderMessages() {
    fillLogPane(els.logPane, timelineFor(state.activeChannelId), createLogRow);
    els.logPane.scrollTop = els.logPane.scrollHeight;
}

function rerenderMessages() {
    const pane = els.logPane;
    if (state.activeChannelId == null) return;
    const nearBottom = pane.scrollHeight - pane.scrollTop - pane.clientHeight < 100;
    const anchor = nearBottom
        ? null
        : Array.from(pane.querySelectorAll(".message[data-message-id]")).find((row) => row.offsetTop + row.offsetHeight > pane.scrollTop);
    const anchorId = anchor ? anchor.dataset.messageId : null;
    const anchorOffset = anchor ? anchor.offsetTop - pane.scrollTop : 0;
    renderMessages();
    if (anchorId == null) return;
    const row = pane.querySelector(`.message[data-message-id="${CSS.escape(anchorId)}"]`);
    if (row) pane.scrollTop = row.offsetTop - anchorOffset;
}

const RECENT_LIMIT = 50;

// Events and messages are capped separately so a burst of hidden events never pushes
// messages out of the All channels and network feeds.
function pushRecent(entry) {
    state.recentEvents.unshift(entry);
    let messages = 0;
    let events = 0;
    state.recentEvents = state.recentEvents.filter((item) => (item.kind === "event" ? ++events : ++messages) <= RECENT_LIMIT);
}

function appendMessage(message) {
    const isEvent = message.kind === "event";
    const channelId = message.channel_id;
    if (channelId != null && message.network_id != null && !findChannel(channelId)) {
        ensureNetworkChannels(message.network_id)
            .then(() => {
                renderMentions();
                renderAllLog();
            })
            .catch(() => {});
    }

    if (isEvent) {
        const list = state.events.get(channelId) || [];
        list.push(message);
        state.events.set(channelId, list);
        pushRecent(message);
        appendAllLogEntry(message);
    } else if (channelId != null) {
        const list = state.messages.get(channelId) || [];
        list.push(message);
        state.messages.set(channelId, list);
        pushRecent(message);
        appendAllLogEntry(message);
    }

    if (!isEvent && isHighlightedMessage(message)) renderMentions();

    if (channelId != null && channelId === state.activeChannelId) {
        if (!isShownEntry(message)) return;
        const followed = appendLogRow(els.logPane, message, isEvent ? createEventRow(message) : createMessageRow(message));
        els.jumpLatest.hidden = followed;
    } else if (!isEvent && channelId != null) {
        const highlighted = isHighlightedMessage(message);
        bumpUnread(channelId, highlighted);
        renderChannels();
        if (highlighted) notifyForeground(message).catch(() => {});
    }
}

// Web Push covers the background; while the page is visible, a highlight in another channel
// shows an in-app toast that jumps to it.
async function notifyForeground(message) {
    if (document.visibilityState !== "visible") return;
    await ensureNetworkChannels(message.network_id).catch(() => {});
    const label = channelNameOf(message) || "a channel";
    showToast(`${label} <${message.sender || ""}> ${message.content || ""}`, {
        highlight: true,
        onClick: () => openChannelAt(message.channel_id, message.id).catch((error) => showSendError(sendErrorText(error))),
    });
}

function appendEvent(event) {
    const payload = Object.assign({ kind: "event" }, event);
    if (payload.channel_id == null && state.activeChannelId != null) {
        payload.channel_id = state.activeChannelId;
    }
    appendMessage(payload);
}

function findChannel(channelId) {
    const active = state.channels.find((item) => item.id === channelId);
    if (active) return active;
    for (const channels of state.networkChannels.values()) {
        const found = channels.find((item) => item.id === channelId);
        if (found) return found;
    }
    return null;
}

function channelNameOf(entry) {
    const found = findChannel(entry.channel_id);
    return found ? found.name : entry.channel || "";
}

function createAllLogRow(entry) {
    const row = document.createElement("div");
    row.className = "all-log-row";

    const time = document.createElement("span");
    time.className = "time";
    time.textContent = formatClock(entry.timestamp);
    time.title = formatFullStamp(entry.timestamp);

    const channel = document.createElement("span");
    channel.className = "channel";
    channel.textContent = channelNameOf(entry);

    const text = document.createElement("span");
    text.className = "text";
    text.textContent = entry.kind === "event"
        ? describeEvent(entry)
        : `${framedNick(entry)} ${entry.content || ""}`;

    row.append(time, channel, text);
    return row;
}

const ALL_LOG_LIMIT = 20;

function feedNearBottom(list) {
    return list.scrollHeight - list.scrollTop - list.clientHeight < 100;
}

// state.recentEvents is newest first; feeds show the newest ALL_LOG_LIMIT entries oldest first.
function fillFeed(list, entries, createRow, toBottom) {
    const follow = toBottom || feedNearBottom(list);
    list.textContent = "";
    for (const entry of entries.slice(0, ALL_LOG_LIMIT).reverse()) list.append(createRow(entry));
    if (follow) list.scrollTop = list.scrollHeight;
}

function appendFeedRow(list, row) {
    const follow = feedNearBottom(list);
    list.append(row);
    while (list.children.length > ALL_LOG_LIMIT) list.removeChild(list.firstElementChild);
    if (follow) list.scrollTop = list.scrollHeight;
}

function excludedFromAllLog(entry) {
    const channel = findChannel(entry.channel_id);
    return Boolean(channel && channel.exclude_from_all_logs);
}

function renderAllLog(toBottom = false) {
    if (!els.allLogList) return;
    fillFeed(els.allLogList, state.recentEvents.filter((item) => isShownEntry(item) && !excludedFromAllLog(item)), createAllLogRow, toBottom);
}

const NETWORK_HISTORY_PAGE = 50;
const NETWORK_LOG_LIMIT = 200;

function networkLogChannels(networkId) {
    return (state.networkChannels.get(networkId) || []).filter((channel) => !channel.exclude_from_all_logs);
}

function inNetworkLog(networkId, entry) {
    return networkLogChannels(networkId).some((channel) => channel.id === entry.channel_id);
}

function networkTimeline(networkId) {
    const channelIds = new Set(networkLogChannels(networkId).map((channel) => channel.id));
    const merged = state.networkLog.messages.filter((message) => channelIds.has(message.channel_id));
    for (const channelId of channelIds) {
        for (const event of state.events.get(channelId) || []) merged.push(Object.assign({ kind: "event" }, event));
    }
    merged.sort(byTimestamp);
    return merged.filter(isShownEntry).slice(-NETWORK_LOG_LIMIT);
}

function createNetworkLogRow(entry) {
    const row = createLogRow(entry);
    const tag = document.createElement("button");
    tag.type = "button";
    tag.className = "channel-tag";
    tag.textContent = channelNameOf(entry);
    tag.title = `Open ${tag.textContent}`;
    tag.addEventListener("click", () => {
        openChannelAt(entry.channel_id, entry.kind === "event" ? null : entry.id).catch((error) => showSendError(sendErrorText(error)));
    });
    const nick = row.querySelector(".nick");
    if (nick) nick.prepend(tag);
    else {
        tag.className = "channel-tag channel-tag-cell";
        row.insertBefore(tag, row.querySelector(".content"));
    }
    return row;
}

function showNetworkLogEmpty() {
    const empty = document.createElement("p");
    empty.className = "muted network-log-empty";
    empty.textContent = "No lines from this network yet.";
    els.networkLogPane.append(empty);
}

function renderNetworkLog(toBottom = false) {
    const networkId = state.networkPageId;
    if (networkId == null) return;
    const pane = els.networkLogPane;
    const follow = toBottom || feedNearBottom(pane);
    const scrollTop = pane.scrollTop;
    const entries = networkTimeline(networkId);
    fillLogPane(pane, entries, createNetworkLogRow);
    if (entries.length === 0 && state.networkLog.loaded) showNetworkLogEmpty();
    pane.scrollTop = follow ? pane.scrollHeight : scrollTop;
}

function trimNetworkLog() {
    const pane = els.networkLogPane;
    const rows = pane.querySelectorAll(".message");
    for (let index = 0; index < rows.length - NETWORK_LOG_LIMIT; index += 1) rows[index].remove();
    let first = pane.firstElementChild;
    while (first && first.classList.contains("date-separator")
        && (!first.nextElementSibling || first.nextElementSibling.classList.contains("date-separator"))) {
        first.remove();
        first = pane.firstElementChild;
    }
    if (state.networkLog.messages.length > NETWORK_LOG_LIMIT * 2) {
        state.networkLog.messages = state.networkLog.messages.slice(-NETWORK_LOG_LIMIT);
    }
}

function appendNetworkLogEntry(entry) {
    const networkId = state.networkPageId;
    if (networkId == null || !inNetworkLog(networkId, entry)) return;
    if (entry.kind !== "event") {
        if (entry.id != null && state.networkLog.messages.some((message) => message.id === entry.id)) return;
        state.networkLog.messages.push(entry);
    }
    if (!isShownEntry(entry)) return;
    const empty = els.networkLogPane.querySelector(".network-log-empty");
    if (empty) empty.remove();
    if (appendLogRow(els.networkLogPane, entry, createNetworkLogRow(entry))) trimNetworkLog();
}

async function loadNetworkLog(networkId) {
    const generation = state.networkLog.generation + 1;
    state.networkLog = { networkId, generation, loaded: false, messages: [] };
    renderNetworkLog(true);
    await ensureNetworkChannels(networkId);
    if (state.networkLog.generation !== generation) return;
    const pages = await Promise.all(networkLogChannels(networkId).map((channel) => (
        api(`/api/channels/${channel.id}/messages?limit=${NETWORK_HISTORY_PAGE}`)
            .then((payload) => payload.data.messages || [])
            .catch(() => [])
    )));
    if (state.networkLog.generation !== generation) return;
    const known = new Set(state.networkLog.messages.map((message) => message.id));
    const fetched = pages.flat().filter((message) => !known.has(message.id));
    state.networkLog.messages = fetched.concat(state.networkLog.messages);
    state.networkLog.loaded = true;
    renderNetworkLog(true);
}

async function openChannelAt(channelId, messageId) {
    const channel = findChannel(channelId);
    if (channel && !state.channels.includes(channel)) await loadChannels(channel.network_id);
    if (messageId != null) await jumpToMessage(channelId, messageId);
    else await selectChannel(channelId);
}

async function openNetworkPage(networkId) {
    const network = state.networks.find((item) => item.id === networkId);
    if (!network) return;
    closeMentions();
    state.networkPageId = networkId;
    els.networkView.setAttribute("aria-label", network.name);
    showMainPage(els.networkView);
    renderNetworks();
    await loadNetworkLog(networkId);
}

const networkChannelLoads = new Map();

function ensureNetworkChannels(networkId) {
    if (networkId == null || state.networkChannels.has(networkId)) return Promise.resolve();
    if (!networkChannelLoads.has(networkId)) {
        const load = api(`/api/networks/${networkId}/channels`)
            .then((payload) => {
                state.networkChannels.set(networkId, (payload.data.channels || []).filter((channel) => channel.joined !== false));
            })
            .finally(() => networkChannelLoads.delete(networkId));
        networkChannelLoads.set(networkId, load);
    }
    return networkChannelLoads.get(networkId);
}

function showMainPage(page) {
    for (const view of [els.networkView, els.mentionsView]) view.hidden = view !== page;
    els.conversation.classList.toggle("page-open", page != null);
}

function closeNetworkPage() {
    if (state.networkPageId == null) return;
    state.networkPageId = null;
    state.networkLog = { networkId: null, generation: state.networkLog.generation + 1, loaded: false, messages: [] };
    els.networkLogPane.textContent = "";
    showMainPage(null);
    renderNetworks();
}

function openNetworkFromSidebar(networkId) {
    if (isMobileLayout()) setSidebarOpen(false);
    if (state.networkPageId === networkId) return;
    openNetworkPage(networkId).catch((error) => showSendError(sendErrorText(error)));
}

function appendAllLogEntry(entry) {
    appendNetworkLogEntry(entry);
    if (!els.allLogList || !isShownEntry(entry) || excludedFromAllLog(entry)) return;
    appendFeedRow(els.allLogList, createAllLogRow(entry));
}

function queueSummaryText() {
    if (state.floodQueueLength <= 0) return "idle";
    const estimate = state.floodEstimatedTime ? ` · by ${formatTime(state.floodEstimatedTime)}` : "";
    return `${state.floodQueueLength} pending${estimate}`;
}

function renderFloodQueue(queues) {
    if (!els.floodItems) return;
    els.floodItems.textContent = "";
    const items = [];
    for (const queue of queues || []) {
        for (const item of queue.items || []) items.push(item);
    }
    if (items.length === 0) {
        const empty = document.createElement("li");
        empty.className = "muted queue-empty";
        empty.textContent = "No queued messages.";
        els.floodItems.append(empty);
        return;
    }
    for (const item of items) {
        const row = document.createElement("li");
        row.className = "queue-item";

        const label = document.createElement("span");
        label.textContent = `${item.channel} ${item.message_type}`;

        const cancel = document.createElement("button");
        cancel.type = "button";
        cancel.className = "ghost";
        cancel.textContent = "Cancel";
        cancel.addEventListener("click", async () => {
            try {
                await api(`/api/flood-queue/${encodeURIComponent(item.id)}`, { method: "DELETE" });
            } catch (error) {
                showSendError(sendErrorText(error));
            }
        });

        row.append(label, cancel);
        els.floodItems.append(row);
    }
}

function renderQueueBadge() {
    els.infoBadge.hidden = state.floodQueueLength <= 0;
    els.infoBadge.textContent = String(state.floodQueueLength);
    const label = state.floodQueueLength > 0 ? `Queue (${state.floodQueueLength} pending)` : "Queue";
    els.infoToggle.title = label;
    els.infoToggle.setAttribute("aria-label", label);
}

renderFloodQueue([]);

async function refreshNetworks() {
    const payload = await api("/api/networks");
    state.networks = payload.data.networks || [];
    for (const network of state.networks) {
        if (network.status) state.networkStatus.set(network.id, network.status);
    }
    refreshOwnNicks();
    renderNetworks();
    renderMentions();
}

function refreshOwnNicks() {
    state.ownNicks = new Set();
    for (const network of state.networks) {
        if (network.nickname) state.ownNicks.add(String(network.nickname));
    }
}

async function loadChannels(networkId) {
    const payload = await api(`/api/networks/${networkId}/channels`);
    state.channels = (payload.data.channels || []).filter((channel) => channel.joined !== false);
    state.networkChannels.set(networkId, state.channels);
    renderChannels();
    if (!state.activeChannelId && state.channels.length > 0) {
        const deepLinked = await selectChannelFromLocation();
        if (!deepLinked) await selectChannel(state.channels[0].id);
    }
}

async function leaveChannel(channel) {
    const network = state.networks.find((item) => item.id === channel.network_id)
        || state.networks[0];
    if (!network) {
        showSendError("Select a network first");
        return;
    }
    if (!window.confirm(`Leave ${channel.name}?`)) return;
    await api(`/api/networks/${network.id}/part`, {
        method: "POST",
        body: JSON.stringify({ channel: channel.name }),
    });
    state.channels = state.channels.filter((item) => item.id !== channel.id);
    state.unread.delete(channel.id);
    if (state.activeChannelId === channel.id) {
        state.activeChannelId = null;
        els.logPane.textContent = "";
        if (state.channels.length > 0) await selectChannel(state.channels[0].id);
    }
    renderChannels();
}

async function selectChannelFromLocation() {
    const match = appPathOf(window.location.pathname).match(/^\/channels\/(\d+)/);
    if (!match) return false;
    const channelId = Number(match[1]);
    const known = state.channels.some((channel) => channel.id === channelId);
    if (!known) return false;
    await selectChannel(channelId);
    return true;
}

async function selectChannel(channelId) {
    closeNetworkPage();
    closeMentions();
    state.activeChannelId = channelId;
    state.unread.delete(channelId);
    renderChannels();
    if (state.membersOpen) {
        renderMembers();
        refreshMembers(channelId).catch(() => {});
    }
    els.logPane.textContent = "";
    const generation = state.history.generation + 1;
    state.history = { channelId, loading: false, exhausted: false, generation };
    const payload = await api(`/api/channels/${channelId}/messages`);
    if (state.history.generation !== generation) return;
    const messages = payload.data.messages || [];
    state.messages.set(channelId, messages);
    state.history.exhausted = messages.length < HISTORY_PAGE;
    renderMessages();
    renderMentions();
    els.jumpLatest.hidden = true;
    markRead(channelId);
}

const HISTORY_PAGE = 200;
const HISTORY_LOAD_THRESHOLD = 100;

// The cursor is the oldest stored message held for the channel; rows added by a search jump are
// placeholders, not history, so they never become the cursor.
function oldestHistoryId(channelId) {
    const message = (state.messages.get(channelId) || []).find((item) => item.id != null && !item.synthetic);
    return message ? message.id : null;
}

async function loadOlderMessages() {
    const history = state.history;
    const channelId = state.activeChannelId;
    if (channelId == null || history.channelId !== channelId || history.loading || history.exhausted) return;
    const before = oldestHistoryId(channelId);
    if (before == null) {
        history.exhausted = true;
        return;
    }

    history.loading = true;
    try {
        const payload = await api(`/api/channels/${channelId}/messages?before=${before}&limit=${HISTORY_PAGE}`);
        if (state.history !== history || state.activeChannelId !== channelId) return;
        const older = payload.data.messages || [];
        if (older.length < HISTORY_PAGE) history.exhausted = true;
        const olderIds = new Set(older.map((message) => message.id));
        const current = (state.messages.get(channelId) || []).filter((message) => {
            if (!message.synthetic || !olderIds.has(message.id)) return true;
            removeSyntheticRow(message.id);
            return false;
        });
        const known = new Set(current.map((message) => message.id).filter((id) => id != null));
        const fresh = older.filter((message) => !known.has(message.id));
        state.messages.set(channelId, fresh.concat(current));
        prependMessageRows(fresh);
    } catch (error) {
        console.warn("could not load older messages", error);
    } finally {
        history.loading = false;
    }
}

// A search jump placeholder whose real row has now been loaded in place.
function removeSyntheticRow(messageId) {
    const row = els.logPane.querySelector(`.message[data-synthetic][data-message-id="${CSS.escape(String(messageId))}"]`);
    if (!row) return;
    const separator = row.previousElementSibling;
    const next = row.nextElementSibling;
    row.remove();
    if (separator && separator.classList.contains("date-separator") && (!next || next.classList.contains("date-separator"))) {
        separator.remove();
    }
}

// Inserts older rows above the current ones without moving what is on screen: the distance from
// the bottom is kept, and the first separator is dropped when the new rows end on its date.
function prependMessageRows(messages) {
    if (messages.length === 0) return;
    const pane = els.logPane;
    const fromBottom = pane.scrollHeight - pane.scrollTop;
    const fragment = document.createDocumentFragment();
    let lastDate = "";
    for (const message of messages) {
        if (!isShownEntry(message)) continue;
        const key = dateKey(message.timestamp);
        if (key && key !== lastDate) {
            fragment.append(createDateSeparator(message.timestamp));
            lastDate = key;
        }
        fragment.append(createMessageRow(message));
    }
    if (!fragment.firstChild) return;
    const first = pane.firstElementChild;
    if (first && first.classList.contains("date-separator") && first.dataset.dateKey === lastDate) first.remove();
    pane.prepend(fragment);
    pane.scrollTop = pane.scrollHeight - fromBottom;
}

function markRead(channelId) {
    if (!state.socket || state.socket.readyState !== WebSocket.OPEN || !state.socketReady) return;
    const messages = state.messages.get(channelId) || [];
    let lastMessageId = 0;
    for (const message of messages) {
        if (message.id && message.id > lastMessageId) lastMessageId = message.id;
    }
    state.socket.send(JSON.stringify({ type: "mark_read", channel_id: channelId, last_message_id: lastMessageId }));
}

function userFacingError(payloadOrError) {
    if (!payloadOrError) return "";
    if (typeof payloadOrError === "string") return payloadOrError;
    const code = payloadOrError.code || (payloadOrError.error && payloadOrError.error.code);
    if (code === "NOT_CONNECTED") {
        return "Not connected to the IRC network (reconnecting…) — your message was not sent.";
    }
    if (code === "CONNECTION_ERROR") {
        return "Could not reach the IRC server — reconnecting";
    }
    if (payloadOrError.message) return payloadOrError.message;
    return "";
}

function sendErrorText(error) {
    return userFacingError(error) || "request failed";
}

function showSendError(text) {
    els.sendError.textContent = text || "";
}

function setSocketStatus(status) {
    state.socketStatus = status;
}

function networkStatusLabel(status) {
    switch (status) {
        case "connected":
            return "Online";
        case "connecting":
            return "Connecting";
        case "reconnecting":
            return "Reconnecting";
        default:
            return "Offline";
    }
}

function connectSocket() {
    if (!state.token) return;

    const scheme = window.location.protocol === "https:" ? "wss" : "ws";
    const socket = new WebSocket(`${scheme}://${window.location.host}${basePath}/ws`);
    state.socket = socket;

    socket.addEventListener("open", () => {
        setSocketStatus("connecting");
        socket.send(JSON.stringify({ type: "auth", token: state.token }));
    });

    socket.addEventListener("message", (event) => {
        let payload;
        try {
            payload = JSON.parse(event.data);
        } catch (_error) {
            return;
        }
        handleSocketMessage(payload);
    });

    socket.addEventListener("close", () => {
        state.socketReady = false;
        setSocketStatus("offline");
        const delay = Math.min(15000, 500 * Math.pow(2, state.socketAttempt));
        state.socketAttempt += 1;
        setTimeout(connectSocket, delay);
    });
}

function handleSocketMessage(payload) {
    switch (payload.type) {
        case "event":
            if (payload.event === "auth_ok") {
                state.socketReady = true;
                state.socketAttempt = 1;
                setSocketStatus("online");
                refreshNetworks().catch(() => {});
            } else if (payload.event === "command_result" || payload.event === "shortcut_result") {
                if (payload.error) showSendError(payload.error);
                if (payload.output) showToast(payload.output);
                runClientActions(payload.actions);
            } else if (payload.event !== "marked_read") {
                appendEvent(payload);
            }
            break;
        case "message":
            appendMessage(Object.assign({ kind: "message" }, payload));
            break;
        case "members":
            if (payload.channel_id != null) {
                state.members.set(payload.channel_id, payload.members || []);
                if (state.activeChannelId === payload.channel_id) renderMembers();
            }
            break;
        case "flood_queue":
            state.floodQueueLength = Number(payload.queue_length) || 0;
            state.floodEstimatedTime = payload.estimated_send_time || null;
            els.floodSummary.textContent = queueSummaryText();
            renderQueueBadge();
            renderFloodQueue([{ items: payload.items || [] }]);
            break;
        case "error":
            showSendError(userFacingError(payload));
            break;
        case "connection": {
            const networkId = payload.network_id;
            const status = payload.status || "disconnected";
            const wasConnected = networkId != null && state.networkStatus.get(networkId) === "connected";
            if (networkId != null) state.networkStatus.set(networkId, status);
            if (status === "connected" && !wasConnected) {
                showToast("Connected to IRC network");
            }
            renderNetworks();
            refreshNetworks().catch(() => {});
            break;
        }
        default:
            break;
    }
}

els.loginSubmit.addEventListener("click", () => {
    state.token = els.tokenInput.value.trim();
    const save = Boolean(els.tokenSave && els.tokenSave.checked);
    if (save && state.token) {
        localStorage.setItem("irc_token", state.token);
    } else {
        localStorage.removeItem("irc_token");
    }
    state.tokenSaved = save && state.token.length > 0;
    els.loginError.textContent = "";
    renderTokenState();
    if (!state.token) return;
    refreshNetworks()
        .then(() => {
            const network = state.networks[0];
            if (network && state.channels.length === 0) return loadChannels(network.id);
        })
        .catch((error) => {
            els.loginError.textContent = error.message;
        });
    connectSocket();
    refreshHighlightWords().catch(() => {});
    refreshSnippets().catch(() => {});
    refreshPushStatus().catch(() => {});
});

if (els.tokenChange) {
    els.tokenChange.addEventListener("click", () => {
        state.tokenSaved = false;
        renderTokenState();
        els.tokenInput.value = "";
        els.tokenInput.focus();
    });
}

if (els.tokenForget) {
    els.tokenForget.addEventListener("click", () => {
        localStorage.removeItem("irc_token");
        state.token = "";
        state.tokenSaved = false;
        if (state.socket) {
            try { state.socket.close(); } catch (_error) {}
        }
        state.socketReady = false;
        setSocketStatus("offline");
        els.tokenInput.value = "";
        els.loginError.textContent = "";
        renderTokenState();
    });
}

if (els.copyTimestampToggle) {
    els.copyTimestampToggle.addEventListener("change", () => {
        state.copyIncludeTimestamp = els.copyTimestampToggle.checked;
        localStorage.setItem("irc_copy_include_timestamp", String(state.copyIncludeTimestamp));
    });
}

function setHiddenLogTypes(hidden) {
    state.hiddenLogTypes = hidden;
    localStorage.setItem(LOG_TYPES_KEY, JSON.stringify(Array.from(hidden)));
    renderLogTypeToggles();
    rerenderMessages();
    renderAllLog();
    renderNetworkLog();
}

function renderLogTypeToggles() {
    for (const input of els.logTypeToggles) input.checked = !state.hiddenLogTypes.has(input.dataset.logType);
}

for (const input of els.logTypeToggles) {
    input.addEventListener("change", () => {
        const hidden = new Set(state.hiddenLogTypes);
        if (input.checked) hidden.delete(input.dataset.logType);
        else hidden.add(input.dataset.logType);
        setHiddenLogTypes(hidden);
    });
}
if (els.logTypesAllOff) els.logTypesAllOff.addEventListener("click", () => setHiddenLogTypes(new Set(HIDABLE_LOG_TYPES)));
if (els.logTypesAllOn) els.logTypesAllOn.addEventListener("click", () => setHiddenLogTypes(new Set()));

els.networkForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    const data = new FormData(els.networkForm);
    const body = {
        name: data.get("name"),
        server_host: data.get("server_host"),
        server_port: Number(data.get("server_port")) || 6697,
        use_tls: data.get("use_tls") === "on",
        encoding: data.get("encoding"),
        nickname: data.get("nickname"),
    };
    const password = data.get("password");
    if (password) body.password = password;
    try {
        await api("/api/networks", { method: "POST", body: JSON.stringify(body) });
        els.networkForm.reset();
        await refreshNetworks();
    } catch (error) {
        showSendError(sendErrorText(error));
    }
});

// Cancel keeps the typed values per network (memory only), so reopening the editor restores them.
function networkEditorValues(network) {
    return {
        name: network.name || "",
        server_host: network.server_host || "",
        server_port: String(network.server_port || 6697),
        encoding: network.encoding || "utf-8",
        nickname: network.nickname || "",
        use_tls: Boolean(network.use_tls),
        password: "",
        clear_password: false,
    };
}

function readNetworkEditor() {
    const fields = els.networkEditForm.elements;
    return {
        name: fields.name.value,
        server_host: fields.server_host.value,
        server_port: fields.server_port.value,
        encoding: fields.encoding.value,
        nickname: fields.nickname.value,
        use_tls: fields.use_tls.checked,
        password: fields.password.value,
        clear_password: fields.clear_password.checked,
    };
}

function syncPasswordClear() {
    const fields = els.networkEditForm.elements;
    fields.password.disabled = fields.clear_password.checked;
    if (fields.clear_password.checked) fields.password.value = "";
}

function openNetworkEditor(network) {
    const fields = els.networkEditForm.elements;
    const values = state.networkDrafts.get(network.id) || networkEditorValues(network);
    const hasPassword = Boolean(network.has_password);
    state.networkEditId = network.id;

    fields.name.value = values.name;
    fields.server_host.value = values.server_host;
    fields.server_port.value = values.server_port;
    fields.encoding.value = values.encoding;
    fields.nickname.value = values.nickname;
    fields.use_tls.checked = values.use_tls;
    fields.password.value = values.password;
    fields.password.placeholder = hasPassword ? "unchanged" : "server password";
    fields.clear_password.checked = hasPassword && values.clear_password;
    els.networkEditClear.hidden = !hasPassword;
    syncPasswordClear();

    els.networkModal.hidden = false;
    fields.name.focus();
}

function closeNetworkEditor({ keepDraft }) {
    const id = state.networkEditId;
    if (id == null) return;
    if (keepDraft) {
        state.networkDrafts.set(id, readNetworkEditor());
    } else {
        state.networkDrafts.delete(id);
    }
    state.networkEditId = null;
    els.networkModal.hidden = true;
    els.networkEditForm.elements.password.value = "";
    const button = els.networkList.querySelector(`[data-edit-network="${id}"]`);
    if (button) button.focus();
}

els.networkEditForm.elements.clear_password.addEventListener("change", syncPasswordClear);
els.networkEditCancel.addEventListener("click", () => closeNetworkEditor({ keepDraft: true }));
els.networkModal.addEventListener("click", (event) => {
    if (event.target === els.networkModal) closeNetworkEditor({ keepDraft: true });
});

els.networkEditForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    const id = state.networkEditId;
    if (id == null) return;
    const values = readNetworkEditor();
    const body = {
        name: values.name,
        server_host: values.server_host,
        server_port: Number(values.server_port) || 6697,
        encoding: values.encoding,
        nickname: values.nickname,
        use_tls: values.use_tls,
    };
    if (values.clear_password) {
        body.password = null;
    } else if (values.password !== "") {
        body.password = values.password;
    }
    try {
        await api(`/api/networks/${id}`, { method: "PATCH", body: JSON.stringify(body) });
        await refreshNetworks();
        closeNetworkEditor({ keepDraft: false });
    } catch (error) {
        showSendError(sendErrorText(error));
    }
});

els.networkModal.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        closeNetworkEditor({ keepDraft: true });
        return;
    }
    if (event.key !== "Tab") return;

    const focusable = Array.from(els.networkModal.querySelectorAll("input, select, button"))
        .filter((node) => !node.disabled && node.offsetParent !== null);
    if (focusable.length === 0) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
    }
});

els.joinForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    const network = state.networks[0];
    if (!network) return;
    const data = new FormData(els.joinForm);
    try {
        await api(`/api/networks/${network.id}/join`, {
            method: "POST",
            body: JSON.stringify({ channel: data.get("channel") }),
        });
        els.joinForm.reset();
        await loadChannels(network.id);
    } catch (error) {
        showSendError(sendErrorText(error));
    }
});

async function loadConfig() {
    try {
        const payload = await api("/api/config");
        const delay = payload.data && payload.data.flood_defaults
            ? payload.data.flood_defaults.delay_ms
            : null;
        if (typeof delay === "number" && delay > 0) state.floodDelayMs = delay;
        const includeTimestamp = payload.data && payload.data.ui
            ? payload.data.ui.copy_include_timestamp
            : null;
        const storedTimestamp = localStorage.getItem("irc_copy_include_timestamp");
        state.copyIncludeTimestamp = storedTimestamp !== null
            ? storedTimestamp === "true"
            : includeTimestamp !== false;
        const push = payload.data && payload.data.push ? payload.data.push : null;
        state.pushConfigured = Boolean(push && push.enabled);
        state.pushPublicKey = push && push.public_key ? push.public_key : null;
    } catch (_error) {}
}

function splitPasteLines(text) {
    return String(text).split(/\r?\n/);
}

function pasteEditorLines() {
    return splitPasteLines(els.pastePreview.value);
}

function updatePasteSummary() {
    const lines = pasteEditorLines();
    const sendable = lines.filter((line) => line.length > 0).length;
    const total = lines.length;
    els.pasteSummary.textContent = state.pasteMode === "newline"
        ? `${total} line(s) in this message`
        : `${total} line(s) in the editor`;
    els.pasteSplitNote.textContent = state.pasteMode === "newline"
        ? "Cancel restores this text (including newlines) to the input for editing."
        : `Will send ${sendable} line(s) separately; empty lines are skipped and full-width spaces are kept.`;
    els.pasteFloodNote.textContent = `Each line is added to the queue with ${state.floodDelayMs}ms between sends.`;
}

function openPasteModal(text, returnFocus, options = {}) {
    state.pasteReturnFocus = returnFocus || null;
    state.pasteMode = options.mode || "paste";
    els.pastePreview.value = String(text == null ? "" : text);
    updatePasteSummary();

    els.pasteModal.hidden = false;
    if (els.pastePreview) {
        els.pastePreview.focus();
        const end = els.pastePreview.value.length;
        els.pastePreview.setSelectionRange(end, end);
    }
}

function closePasteModal({ restoreFocus = true } = {}) {
    els.pasteModal.hidden = true;
    const target = state.pasteReturnFocus;
    state.pasteReturnFocus = null;
    state.pasteMode = "paste";
    els.pastePreview.value = "";
    if (restoreFocus && target && typeof target.focus === "function") target.focus();
}

function cancelPaste() {
    const edited = els.pastePreview.value;
    const restoreToInput = state.pasteMode === "newline" || splitPasteLines(edited).length > 1;
    closePasteModal({ restoreFocus: false });
    els.messageInput.value = restoreToInput ? edited : "";
    els.messageInput.focus();
}

async function confirmPasteSend(messageType = "privmsg") {
    const lines = pasteEditorLines().filter((line) => line.length > 0);
    const returnFocus = state.pasteReturnFocus;
    closePasteModal({ restoreFocus: false });
    els.messageInput.value = "";

    for (const line of lines) {
        if (!state.activeChannelId) break;
        try {
            await sendQueuedLine(line, messageType);
        } catch (error) {
            showSendError(sendErrorText(error));
            break;
        }
    }

    if (returnFocus && typeof returnFocus.focus === "function") returnFocus.focus();
    else els.messageInput.focus();
}

async function sendQueuedLine(content, messageType) {
    const path = messageType === "notice"
        ? `/api/channels/${state.activeChannelId}/notice`
        : `/api/channels/${state.activeChannelId}/messages`;
    const body = messageType === "notice"
        ? { content }
        : { content, message_type: messageType };
    await api(path, { method: "POST", body: JSON.stringify(body) });
}

async function sendMessage(content, messageType) {
    if (content.length === 0 || !state.activeChannelId) return;
    showSendError("");
    try {
        await sendQueuedLine(content, messageType);
        els.messageInput.value = "";
    } catch (error) {
        showSendError(sendErrorText(error));
    }
}

function handleInputText(text) {
    const trimmed = text.trim();
    if (trimmed.startsWith("//")) {
        sendMessage(trimmed.slice(1), "privmsg").catch((error) => showSendError(sendErrorText(error)));
        return true;
    }
    if (/^\/[A-Za-z]/.test(trimmed)) {
        return sendCommand(trimmed);
    }
    return false;
}

els.sendForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    const text = els.messageInput.value;
    if (handleInputText(text)) return;
    if (/\r?\n/.test(text)) {
        openPasteModal(text, els.messageInput);
        return;
    }
    await sendMessage(text, "privmsg");
});

els.messageInput.addEventListener("keydown", async (event) => {
    if (event.key !== "Enter") return;
    if (event.shiftKey) {
        event.preventDefault();
        const start = els.messageInput.selectionStart ?? els.messageInput.value.length;
        const end = els.messageInput.selectionEnd ?? els.messageInput.value.length;
        const value = els.messageInput.value;
        els.messageInput.value = `${value.slice(0, start)}\n${value.slice(end)}`;
        openPasteModal(els.messageInput.value, els.messageInput, { mode: "newline" });
        return;
    }

    event.preventDefault();
    const text = els.messageInput.value;
    if (handleInputText(text)) return;
    if (/\r?\n/.test(text)) {
        openPasteModal(text, els.messageInput);
        return;
    }
    const messageType = event.ctrlKey || event.metaKey ? "notice" : "privmsg";
    await sendMessage(text, messageType);
});

els.messageInput.addEventListener("paste", (event) => {
    const clipboard = event.clipboardData;
    if (!clipboard) return;
    const text = clipboard.getData("text/plain");
    if (!/\r?\n/.test(text)) return;

    event.preventDefault();
    els.messageInput.value = text;
    openPasteModal(text, els.messageInput);
});

els.pasteSend.addEventListener("click", () => {
    confirmPasteSend("privmsg").catch((error) => showSendError(sendErrorText(error)));
});

els.pasteNotice.addEventListener("click", () => {
    confirmPasteSend("notice").catch((error) => showSendError(sendErrorText(error)));
});

els.pasteCancel.addEventListener("click", () => {
    cancelPaste();
});

els.pastePreview.addEventListener("input", () => {
    updatePasteSummary();
});

els.pasteModal.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        cancelPaste();
        return;
    }

    if (event.key === "Enter") {
        if (event.target && event.target.tagName === "BUTTON") {
            return;
        }
        if (event.target === els.pastePreview) {
            return;
        }
        event.preventDefault();
        confirmPasteSend("privmsg").catch((error) => showSendError(sendErrorText(error)));
        return;
    }

    if (event.key !== "Tab") return;

    const focusable = Array.from(els.pasteModal.querySelectorAll(
        'button, [href], textarea, select',
    )).filter((node) => !node.disabled && node.offsetParent !== null);
    if (focusable.length === 0) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
    }
});

function showToast(text, { highlight = false, onClick = null } = {}) {
    if (!els.toast) return;
    els.toast.textContent = text;
    els.toast.hidden = false;
    els.toast.classList.toggle("highlight", highlight);
    els.toast.classList.toggle("actionable", Boolean(onClick));
    showToast.onClick = onClick;
    clearTimeout(showToast.timer);
    showToast.timer = setTimeout(() => {
        els.toast.hidden = true;
        showToast.onClick = null;
    }, onClick ? 6000 : 2400);
}

els.toast.addEventListener("click", () => {
    const onClick = showToast.onClick;
    if (!onClick) return;
    els.toast.hidden = true;
    showToast.onClick = null;
    onClick();
});

function setCopyMode(active) {
    if (state.copyMode === active) return;
    state.copyMode = active;
    document.body.classList.toggle("copy-mode", active);
    if (els.copyModeBadge) els.copyModeBadge.hidden = !active;
    if (!active) {
        state.copyDragging = false;
        setCopyHover(null);
    }
}

function updateCopySelection() {
    for (const row of els.logPane.querySelectorAll(".message.copy-selected")) {
        row.classList.remove("copy-selected");
    }
    for (const id of state.copySelectedIds) {
        const row = els.logPane.querySelector(`.message[data-message-id="${CSS.escape(id)}"]`);
        if (row) row.classList.add("copy-selected");
    }
}

function toggleCopyMessage(row) {
    const id = row.dataset.messageId;
    if (!id) return;
    if (state.copySelectedIds.has(id)) {
        state.copySelectedIds.delete(id);
        row.classList.remove("copy-selected");
    } else {
        state.copySelectedIds.add(id);
        row.classList.add("copy-selected");
    }
}

function setCopyHover(id) {
    if (state.copyHoverId === id) return;
    if (state.copyHoverId != null) {
        const previous = els.logPane.querySelector(`.message[data-message-id="${CSS.escape(String(state.copyHoverId))}"]`);
        if (previous) previous.classList.remove("copy-hover");
    }
    state.copyHoverId = id;
    if (id != null) {
        const row = els.logPane.querySelector(`.message[data-message-id="${CSS.escape(String(id))}"]`);
        if (row) row.classList.add("copy-hover");
    }
}

function formatCopyLine(id) {
    const message = state.copyMessages.get(String(id));
    if (!message) return null;
    const nick = message.sender || "";
    const content = message.content || "";
    if (state.copyIncludeTimestamp) {
        const stamp = formatTime(message.timestamp);
        return `[${stamp}] <${nick}> ${content}`;
    }
    return `<${nick}> ${content}`;
}

function buildCopyText() {
    const rows = Array.from(els.logPane.querySelectorAll(".message[data-message-id]"));
    const lines = [];
    for (const row of rows) {
        const id = row.dataset.messageId;
        if (!state.copySelectedIds.has(id)) continue;
        const line = formatCopyLine(id);
        if (line !== null) lines.push(line);
    }
    return lines.join("\n");
}

async function finishCopySelection() {
    if (state.copySelectedIds.size === 0) return;
    const text = buildCopyText();
    state.copySelectedIds.clear();
    updateCopySelection();
    if (!text) return;

    try {
        if (!navigator.clipboard || typeof navigator.clipboard.writeText !== "function") {
            throw new Error("Clipboard API is unavailable");
        }
        await navigator.clipboard.writeText(text);
        showToast("Copied messages");
    } catch (_error) {
        openCopyFallback(text);
    }
}

function openCopyFallback(text) {
    els.copyFallback.value = text;
    els.copyModal.hidden = false;
    els.copyFallback.focus();
    els.copyFallback.select();
}

function closeCopyFallback() {
    els.copyModal.hidden = true;
    els.copyFallback.value = "";
}

document.addEventListener("keydown", (event) => {
    if (event.key === "Alt") {
        setCopyMode(true);
    }
});

document.addEventListener("keyup", (event) => {
    if (event.key === "Alt") {
        setCopyMode(false);
        finishCopySelection().catch(() => {});
    }
});

window.addEventListener("blur", () => {
    if (!state.copyMode) return;
    setCopyMode(false);
    finishCopySelection().catch(() => {});
});

els.logPane.addEventListener("mousedown", (event) => {
    if (!event.altKey) return;
    setCopyMode(true);
    const row = event.target.closest(".message[data-message-id]");
    if (!row) return;
    event.preventDefault();
    state.copyDragging = true;
    toggleCopyMessage(row);
});

els.logPane.addEventListener("mousemove", (event) => {
    if (!state.copyMode) return;
    const row = event.target.closest(".message[data-message-id]");
    setCopyHover(row ? row.dataset.messageId : null);
    if (!state.copyDragging) return;
    if (!row) return;
    event.preventDefault();
    if (!state.copySelectedIds.has(row.dataset.messageId)) {
        toggleCopyMessage(row);
    }
});

els.logPane.addEventListener("mouseleave", () => {
    if (state.copyMode) setCopyHover(null);
});

document.addEventListener("mouseup", () => {
    state.copyDragging = false;
});

els.logPane.addEventListener("selectstart", (event) => {
    if (state.copyMode) event.preventDefault();
});

els.copyClose.addEventListener("click", () => {
    closeCopyFallback();
});

els.copyModal.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
        event.preventDefault();
        closeCopyFallback();
    }
});

function base64UrlToUint8Array(value) {
    const padded = value.replace(/-/g, "+").replace(/_/g, "/") + "=".repeat((4 - (value.length % 4)) % 4);
    const raw = atob(padded);
    const bytes = new Uint8Array(raw.length);
    for (let index = 0; index < raw.length; index += 1) bytes[index] = raw.charCodeAt(index);
    return bytes;
}

async function registerServiceWorker() {
    if (!("serviceWorker" in navigator)) return null;
    try {
        // The versioned URL is a different script URL, so the browser installs the new worker and
        // skipWaiting/claim in the worker take over the open tabs without a hard reload.
        const registration = await navigator.serviceWorker.register(serviceWorkerUrl, { updateViaCache: "none" });
        await registration.update().catch(() => {});
        return registration;
    } catch (_error) {
        return null;
    }
}

function pushSupported() {
    return "serviceWorker" in navigator && "PushManager" in window && "Notification" in window;
}

async function readPushState() {
    if (!state.pushConfigured) return "unconfigured";
    if (!pushSupported()) return "unsupported";
    try {
        const registration = await navigator.serviceWorker.ready;
        if (await registration.pushManager.getSubscription()) return "subscribed";
        return Notification.permission === "denied" ? "blocked" : "unsubscribed";
    } catch (_error) {
        return "unavailable";
    }
}

const PUSH_VIEW = {
    unconfigured: { text: "Not configured on this server.", actions: [] },
    unsupported: { text: "This browser does not support notifications.", actions: [] },
    blocked: { text: "Blocked in this browser's site settings.", actions: [] },
    unavailable: { text: "Unavailable in this browser right now.", actions: [] },
    unsubscribed: { text: "Off for this browser.", actions: ["enable"] },
    subscribed: { text: "On for this browser.", actions: ["disable", "test"] },
};

function renderPushState(pushState) {
    const view = PUSH_VIEW[pushState];
    els.pushStatus.textContent = view.text;
    els.pushEnable.hidden = !view.actions.includes("enable");
    els.pushDisable.hidden = !view.actions.includes("disable");
    els.pushTest.hidden = !view.actions.includes("test");
    els.pushActions.hidden = view.actions.length === 0;
}

function showPushError(message) {
    els.pushError.textContent = message;
    els.pushError.hidden = !message;
}

async function refreshPushStatus() {
    renderPushState(await readPushState());
}

async function runPushAction(action) {
    showPushError("");
    try {
        await action();
    } catch (error) {
        showPushError(error.message);
    }
    await refreshPushStatus();
}

async function enablePush() {
    if (!state.pushConfigured || !state.pushPublicKey) throw new Error("Notifications are not configured on this server.");
    const permission = await Notification.requestPermission();
    if (permission !== "granted") throw new Error(`Notification permission was ${permission}.`);
    const registration = await navigator.serviceWorker.ready;
    let subscription = await registration.pushManager.getSubscription();
    if (!subscription) {
        subscription = await registration.pushManager.subscribe({
            userVisibleOnly: true,
            applicationServerKey: base64UrlToUint8Array(state.pushPublicKey),
        });
    }
    const payload = subscription.toJSON();
    await api("/api/push/subscribe", {
        method: "POST",
        body: JSON.stringify({
            endpoint: payload.endpoint,
            p256dh: payload.keys.p256dh,
            auth: payload.keys.auth,
        }),
    });
}

async function disablePush() {
    if (!("serviceWorker" in navigator)) return;
    const registration = await navigator.serviceWorker.ready;
    const subscription = await registration.pushManager.getSubscription();
    if (!subscription) return;
    const endpoint = subscription.endpoint;
    await subscription.unsubscribe();
    await api("/api/push/unsubscribe", {
        method: "POST",
        body: JSON.stringify({ endpoint }),
    });
}

async function sendPushTest() {
    const payload = await api("/api/push/test", { method: "POST" });
    showToast(`Test notification: ${payload.data.sent} sent, ${payload.data.removed} removed`);
}

els.pushEnable.addEventListener("click", () => runPushAction(enablePush));
els.pushDisable.addEventListener("click", () => runPushAction(disablePush));
els.pushTest.addEventListener("click", () => runPushAction(sendPushTest));

function renderTokenState() {
    const saved = state.tokenSaved && state.token.length > 0;
    if (els.tokenFormWrap) els.tokenFormWrap.hidden = saved;
    if (els.tokenSavedWrap) els.tokenSavedWrap.hidden = !saved;
    if (!saved && els.tokenInput) els.tokenInput.value = state.token;
    const hasToken = state.token.length > 0;
    if (els.settingsGrid) els.settingsGrid.hidden = !hasToken;
    if (els.settingsLocked) els.settingsLocked.hidden = hasToken;
    if (els.copyTimestampToggle) els.copyTimestampToggle.checked = state.copyIncludeTimestamp;
    renderLogTypeToggles();
    if (els.tokenSave) els.tokenSave.checked = saved;
}

const panelClosers = { settings: closeSettings, members: closeMembers };

function closePanels(keep) {
    for (const [name, close] of Object.entries(panelClosers)) {
        if (name !== keep) close();
    }
}

function openSettings() {
    state.settingsOpen = true;
    setPopover(null);
    closePanels("settings");
    els.settingsView.hidden = false;
    void els.settingsView.offsetWidth;
    els.settingsView.classList.add("open");
    document.body.classList.add("settings-open");
    els.settingsToggle.setAttribute("aria-pressed", "true");
    renderTokenState();
    if (state.token.length > 0) {
        refreshHighlightWords().catch(() => {});
        refreshSnippets().catch(() => {});
        refreshPushStatus().catch(() => {});
    }
}

function closeSettings() {
    state.settingsOpen = false;
    els.settingsView.classList.remove("open");
    els.settingsView.hidden = true;
    document.body.classList.remove("settings-open");
    els.settingsToggle.setAttribute("aria-pressed", "false");
    if (els.settingsLocked) els.settingsLocked.hidden = true;
}

function openMembers() {
    state.membersOpen = true;
    setPopover(null);
    closePanels("members");
    els.membersView.hidden = false;
    void els.membersView.offsetWidth;
    els.membersView.classList.add("open");
    els.membersToggle.setAttribute("aria-pressed", "true");
    renderMembers();
    if (state.activeChannelId != null) {
        refreshMembers(state.activeChannelId).catch(() => {});
    }
}

function closeMembers() {
    state.membersOpen = false;
    els.membersView.classList.remove("open");
    els.membersView.hidden = true;
    els.membersToggle.setAttribute("aria-pressed", "false");
}

function openMentions() {
    if (state.mentionsOpen) return;
    closeNetworkPage();
    state.mentionsOpen = true;
    showMainPage(els.mentionsView);
    els.mentionsOpen.classList.add("active");
    renderMentions();
}

function closeMentions() {
    if (!state.mentionsOpen) return;
    state.mentionsOpen = false;
    showMainPage(null);
    els.mentionsOpen.classList.remove("active");
}

function renderMembers() {
    if (!els.membersList) return;
    els.membersList.textContent = "";
    const channel = activeChannel();
    if (!channel) {
        els.membersChannel.textContent = "Select a channel to see its members.";
        const empty = document.createElement("li");
        empty.className = "muted";
        empty.textContent = "select a channel";
        els.membersList.append(empty);
        return;
    }
    els.membersChannel.textContent = `${channel.name} (${(state.members.get(channel.id) || []).length} members)`;
    const members = state.members.get(channel.id) || [];
    if (members.length === 0) {
        const empty = document.createElement("li");
        empty.className = "muted";
        empty.textContent = "No member list yet.";
        els.membersList.append(empty);
        return;
    }
    const ownNicks = new Set(Array.from(state.ownNicks, (nick) => String(nick).toLowerCase()));
    for (const member of members) {
        const item = document.createElement("li");
        if (ownNicks.has(String(member.nick || "").toLowerCase())) item.className = "member-own";
        if (member.prefix) {
            const prefix = document.createElement("span");
            prefix.className = "member-prefix";
            prefix.textContent = member.prefix;
            item.append(prefix);
        }
        const nick = document.createElement("span");
        nick.className = "member-nick";
        nick.textContent = member.nick || "";
        item.append(nick);
        els.membersList.append(item);
    }
}

async function refreshMembers(channelId) {
    if (channelId == null) return;
    try {
        const payload = await api(`/api/channels/${channelId}/members`);
        state.members.set(channelId, payload.data.members || []);
    } catch (_error) {
        if (!state.members.has(channelId)) state.members.set(channelId, []);
    }
    if (state.activeChannelId === channelId) renderMembers();
}

async function refreshHighlightWords() {
    try {
        const payload = await api("/api/highlight-words");
        state.highlightWords = payload.data.words || [];
    } catch (_error) {
        state.highlightWords = [];
    }
    renderHighlightWords();
    renderMentions();
}

function renderHighlightWords() {
    if (!els.highlightList) return;
    els.highlightList.textContent = "";
    if (state.highlightWords.length === 0) {
        const empty = document.createElement("li");
        empty.className = "muted";
        empty.textContent = "No highlight words yet.";
        els.highlightList.append(empty);
        return;
    }
    for (const word of state.highlightWords) {
        const item = document.createElement("li");
        const label = document.createElement("span");
        label.textContent = word.is_regex ? `/${word.word}/` : word.word;

        const remove = document.createElement("button");
        remove.type = "button";
        remove.className = "ghost";
        remove.textContent = "Remove";
        remove.addEventListener("click", () => {
            api(`/api/highlight-words/${word.id}`, { method: "DELETE" })
                .then(refreshHighlightWords)
                .catch((error) => showSendError(sendErrorText(error)));
        });

        item.append(label, remove);
        els.highlightList.append(item);
    }
}

async function refreshSnippets() {
    try {
        const payload = await api("/api/snippets");
        state.snippets = payload.data.snippets || [];
    } catch (_error) {
        state.snippets = [];
    }
    renderSnippets();
}

function renderSnippets() {
    els.snippetList.textContent = "";
    for (const snippet of state.snippets) {
        const item = document.createElement("li");
        const label = document.createElement("span");
        label.textContent = snippet.name;

        const actions = document.createElement("span");
        actions.className = "row";

        const send = document.createElement("button");
        send.type = "button";
        send.className = "ghost";
        send.textContent = "Send";
        send.addEventListener("click", () => {
            if (!state.activeChannelId) {
                showSendError("Select a channel first");
                return;
            }
            sendQueuedLine(snippet.content, "privmsg").catch((error) => showSendError(sendErrorText(error)));
        });

        const remove = document.createElement("button");
        remove.type = "button";
        remove.className = "ghost";
        remove.textContent = "Remove";
        remove.addEventListener("click", () => {
            api(`/api/snippets/${snippet.id}`, { method: "DELETE" })
                .then(refreshSnippets)
                .catch((error) => showSendError(sendErrorText(error)));
        });

        actions.append(send, remove);
        item.append(label, actions);
        els.snippetList.append(item);
    }
}

async function refreshPluginDirectory() {
    try {
        const payload = await api("/api/plugins");
        state.pluginDirectory = payload.data;
    } catch (_error) {
        state.pluginDirectory = null;
    }
}

function openSnippetPalette() {
    els.snippetPalette.textContent = "";
    if (state.snippets.length === 0) {
        const empty = document.createElement("li");
        empty.textContent = "No snippets yet.";
        els.snippetPalette.append(empty);
    }
    for (const snippet of state.snippets) {
        const item = document.createElement("li");
        const button = document.createElement("button");
        button.type = "button";
        button.className = "ghost channel-button";
        button.textContent = snippet.name;
        button.addEventListener("click", () => {
            closeSnippetPalette();
            if (!state.activeChannelId) {
                showSendError("Select a channel first");
                return;
            }
            sendQueuedLine(snippet.content, "privmsg").catch((error) => showSendError(sendErrorText(error)));
        });
        item.append(button);
        els.snippetPalette.append(item);
    }
    els.snippetModal.hidden = false;
    const first = els.snippetPalette.querySelector("button") || els.snippetPaletteClose;
    if (first) first.focus();
}

function closeSnippetPalette() {
    els.snippetModal.hidden = true;
    els.messageInput.focus();
}

function runClientActions(actions) {
    for (const action of actions || []) {
        if (action.type === "open_snippet_palette") openSnippetPalette();
        if (action.type === "focus_search") {
            setPopover("search");
            const input = els.searchForm.querySelector('input[name="q"]');
            if (input) input.focus();
        }
    }
}

function sendCommand(text) {
    if (!state.socket || state.socket.readyState !== WebSocket.OPEN || !state.socketReady) {
        showSendError("WebSocket is not connected");
        return false;
    }
    state.socket.send(JSON.stringify({
        type: "command",
        text,
        channel_id: state.activeChannelId,
    }));
    els.messageInput.value = "";
    return true;
}

function sendShortcut(id) {
    if (!state.socket || state.socket.readyState !== WebSocket.OPEN || !state.socketReady) {
        return;
    }
    state.socket.send(JSON.stringify({ type: "shortcut", id, channel_id: state.activeChannelId }));
}

function shortcutIdFor(event) {
    const directory = state.pluginDirectory;
    if (!directory) return null;
    const modifiers = [];
    if (event.ctrlKey) modifiers.push("ctrl");
    if (event.altKey) modifiers.push("alt");
    if (event.shiftKey) modifiers.push("shift");
    if (event.metaKey) modifiers.push("meta");
    const key = String(event.key || "").toLowerCase();
    for (const shortcut of directory.shortcuts || []) {
        const defined = (shortcut.modifiers || []).slice().sort().join("+");
        const pressed = modifiers.slice().sort().join("+");
        if (defined === pressed && shortcut.key === key) {
            return shortcut.id;
        }
    }
    return null;
}

const popovers = {
    search: {
        toggle: els.searchToggle,
        panel: els.searchPopover,
        onOpen: () => {
            const input = els.searchForm.querySelector('input[name="q"]');
            if (input) input.value = state.searchQuery;
        },
    },
    info: { toggle: els.infoToggle, panel: els.infoPopover },
    channelMenu: { toggle: els.channelMenuToggle, panel: els.channelMenu, onOpen: () => renderChannelMenu() },
};

function setPopover(name) {
    state.openPopover = name;
    for (const [key, popover] of Object.entries(popovers)) {
        const open = key === name;
        popover.panel.hidden = !open;
        popover.toggle.setAttribute("aria-pressed", String(open));
        popover.toggle.setAttribute("aria-expanded", String(open));
    }
    if (!name) return;
    closePanels(null);
    if (popovers[name].onOpen) popovers[name].onOpen();
}

function togglePopover(name) {
    setPopover(state.openPopover === name ? null : name);
}

function channelMenuItems(channel) {
    const index = state.channels.indexOf(channel);
    return [
        { label: "Show in All channels", checked: !channel.exclude_from_all_logs, run: () => setExcludedFromAllLog(channel, !channel.exclude_from_all_logs) },
        index > 0 && { label: "Move up", keepOpen: true, run: () => moveChannel(channel, -1) },
        index >= 0 && index < state.channels.length - 1 && { label: "Move down", keepOpen: true, run: () => moveChannel(channel, 1) },
        { label: "Copy link", run: () => copyChannelLink(channel) },
        { label: `Leave ${channel.name}`, run: () => leaveChannel(channel) },
    ].filter(Boolean);
}

function renderChannelMenu() {
    const channel = activeChannel();
    if (!channel) {
        setPopover(null);
        return;
    }
    els.channelMenuTitle.textContent = channel.name;
    els.channelMenuItems.textContent = "";
    for (const entry of channelMenuItems(channel)) {
        const item = document.createElement("li");
        const button = document.createElement("button");
        button.type = "button";
        button.className = "ghost menu-item";
        button.textContent = entry.label;
        if (entry.checked === undefined) {
            button.setAttribute("role", "menuitem");
        } else {
            button.setAttribute("role", "menuitemcheckbox");
            button.setAttribute("aria-checked", String(entry.checked));
        }
        button.addEventListener("click", () => {
            if (!entry.keepOpen) setPopover(null);
            Promise.resolve(entry.run()).catch((error) => showSendError(sendErrorText(error)));
        });
        item.append(button);
        els.channelMenuItems.append(item);
    }
}

async function setExcludedFromAllLog(channel, excluded) {
    const payload = await api(`/api/channels/${channel.id}`, {
        method: "PATCH",
        body: JSON.stringify({ exclude_from_all_logs: excluded }),
    });
    channel.exclude_from_all_logs = Boolean(payload.data.channel.exclude_from_all_logs);
    renderAllLog();
    if (state.networkPageId === channel.network_id) await loadNetworkLog(channel.network_id);
    showToast(channel.exclude_from_all_logs ? `${channel.name} hidden from All channels` : `${channel.name} shown in All channels`);
}

let channelMoveInFlight = false;

async function moveChannel(channel, offset) {
    const from = state.channels.indexOf(channel);
    const to = from + offset;
    if (channelMoveInFlight || from < 0 || to < 0 || to >= state.channels.length) return;
    const order = state.channels.slice();
    order.splice(from, 1);
    order.splice(to, 0, channel);
    channelMoveInFlight = true;
    try {
        await api(`/api/networks/${channel.network_id}/channel-order`, {
            method: "PUT",
            body: JSON.stringify({ channel_ids: order.map((item) => item.id) }),
        });
    } finally {
        channelMoveInFlight = false;
    }
    if (!state.channels.includes(channel)) return;
    state.channels = order.filter((item) => state.channels.includes(item));
    state.networkChannels.set(channel.network_id, state.channels);
    renderChannels();
    const label = offset < 0 ? "Move up" : "Move down";
    const again = Array.from(els.channelMenuItems.querySelectorAll("button")).find((button) => button.textContent === label);
    if (again) again.focus();
}

async function copyChannelLink(channel) {
    const link = `${window.location.origin}${basePath}/channels/${channel.id}`;
    try {
        await navigator.clipboard.writeText(link);
        showToast("Copied channel link");
    } catch (_error) {
        openCopyFallback(link);
    }
}

function renderSearchResults(results, statusText) {
    els.searchStatus.textContent = statusText || "";
    els.searchResults.textContent = "";
    for (const hit of results) {
        const item = document.createElement("li");
        const button = document.createElement("button");
        button.type = "button";
        button.className = "search-result";

        const meta = document.createElement("span");
        meta.className = "meta";
        meta.textContent = `${hit.channel || "(direct)"} · ${hit.sender} · ${formatTime(hit.timestamp)}`;

        const snip = document.createElement("span");
        snip.className = "snip";
        renderSnippet(snip, hit.snippet || hit.content || "");

        button.append(meta, snip);
        button.addEventListener("click", () => jumpToSearchHit(hit).catch((error) => showSendError(sendErrorText(error))));
        item.append(button);
        els.searchResults.append(item);
    }
}

function renderSnippet(container, text) {
    const parts = String(text).split(/(<mark>.*?<\/mark>)/g);
    for (const part of parts) {
        if (part.startsWith("<mark>") && part.endsWith("</mark>")) {
            const mark = document.createElement("mark");
            mark.textContent = part.slice(6, -7);
            container.append(mark);
        } else if (part.length > 0) {
            container.append(document.createTextNode(part));
        }
    }
}

async function jumpToSearchHit(hit) {
    if (hit.channel_id == null) return;
    const channel = state.channels.find((item) => item.id === hit.channel_id);
    if (!channel) {
        await loadChannels(hit.network_id);
    }
    await selectChannel(hit.channel_id);
    let target = Array.from(els.logPane.querySelectorAll(".message")).find(
        (node) => node.dataset.messageId === String(hit.message_id),
    );

    if (!target) {
        const synthetic = {
            id: hit.message_id,
            channel_id: hit.channel_id,
            sender: hit.sender,
            content: hit.snippet || hit.content || "",
            timestamp: hit.timestamp,
            is_outgoing: false,
            synthetic: true,
        };
        const separators = els.logPane.querySelectorAll(".date-separator");
        const lastKey = separators.length > 0
            ? separators[separators.length - 1].dataset.dateKey
            : "";
        const key = dateKey(synthetic.timestamp);
        if (key && key !== lastKey) els.logPane.append(createDateSeparator(synthetic.timestamp));
        target = createMessageRow(synthetic);
        target.dataset.synthetic = "1";
        els.logPane.append(target);
        const list = state.messages.get(hit.channel_id) || [];
        list.push(synthetic);
        state.messages.set(hit.channel_id, list);
    }

    pulseRow(target);
}

function pulseRow(row) {
    row.classList.add("target");
    row.scrollIntoView({ block: "center" });
    setTimeout(() => row.classList.remove("target"), 1600);
}

async function jumpToMessage(channelId, messageId) {
    await selectChannel(channelId);
    const row = els.logPane.querySelector(`.message[data-message-id="${CSS.escape(String(messageId))}"]`);
    if (row) pulseRow(row);
}

els.searchForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    const data = new FormData(els.searchForm);
    const q = String(data.get("q") || "").trim();
    if (!q) return;
    state.searchQuery = q;
    state.searchStatusText = "Searching...";
    renderSearchResults(state.searchResults, state.searchStatusText);

    try {
        const params = new URLSearchParams({ q });
        const payload = await api(`/api/search?${params.toString()}`);
        const data = payload.data || {};
        const results = data.results || [];
        state.searchResults = results;
        state.searchStatusText = data.fuzzy === false && data.hint
            ? `${results.length} result(s). ${data.hint}`
            : results.length === 0
                ? "No matches."
                : `${results.length} result(s)`;
        renderSearchResults(state.searchResults, state.searchStatusText);
        els.searchResults.scrollTop = 0;
    } catch (error) {
        state.searchStatusText = "";
        renderSearchResults(state.searchResults, state.searchStatusText);
        showSendError(sendErrorText(error));
    }
});

for (const [name, popover] of Object.entries(popovers)) {
    popover.toggle.addEventListener("click", () => togglePopover(name));
}
els.searchClose.addEventListener("click", () => setPopover(null));
els.infoClose.addEventListener("click", () => setPopover(null));

document.addEventListener("mousedown", (event) => {
    if (!state.openPopover) return;
    const popover = popovers[state.openPopover];
    if (popover.panel.contains(event.target) || popover.toggle.contains(event.target)) return;
    setPopover(null);
});

els.allLogToggle.addEventListener("click", () => {
    state.showAllLog = !state.showAllLog;
    els.allLogPane.hidden = !state.showAllLog;
    els.conversation.classList.toggle("all-log-open", state.showAllLog);
    els.allLogToggle.setAttribute("aria-pressed", String(state.showAllLog));
    if (state.showAllLog) renderAllLog(true);
});

els.jumpLatest.addEventListener("click", () => {
    els.logPane.scrollTop = els.logPane.scrollHeight;
    els.jumpLatest.hidden = true;
});

function isMobileLayout() {
    return window.matchMedia("(max-width: 768px)").matches;
}

function setSidebarOpen(open) {
    els.sidebar.classList.toggle("open", open);
    els.menuToggle.setAttribute("aria-pressed", String(open));
    document.body.classList.toggle("sidebar-open", open);
}

els.menuToggle.addEventListener("click", () => {
    setSidebarOpen(!els.sidebar.classList.contains("open"));
});

// Tapping outside the open drawer (the backdrop) closes it.
document.addEventListener("pointerdown", (event) => {
    if (!els.sidebar.classList.contains("open")) return;
    if (els.sidebar.contains(event.target)) return;
    if (els.menuToggle.contains(event.target)) return;
    setSidebarOpen(false);
});

els.sidebar.addEventListener("click", (event) => {
    if (!isMobileLayout()) return;
    if (event.target.closest("summary")) return;
    if (event.target.closest("button, a")) setSidebarOpen(false);
});

window.addEventListener("resize", () => {
    if (!isMobileLayout() && els.sidebar.classList.contains("open")) {
        setSidebarOpen(false);
    }
});

els.logPane.addEventListener("scroll", () => {
    const nearBottom = els.logPane.scrollHeight - els.logPane.scrollTop - els.logPane.clientHeight < 100;
    els.jumpLatest.hidden = nearBottom;
    if (els.logPane.scrollTop < HISTORY_LOAD_THRESHOLD) loadOlderMessages();
}, { passive: true });

els.snippetForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    const data = new FormData(els.snippetForm);
    try {
        await api("/api/snippets", {
            method: "POST",
            body: JSON.stringify({
                name: String(data.get("name") || "").trim(),
                content: String(data.get("content") || ""),
            }),
        });
        els.snippetForm.reset();
        await refreshSnippets();
    } catch (error) {
        showSendError(sendErrorText(error));
    }
});

els.snippetPaletteClose.addEventListener("click", () => {
    closeSnippetPalette();
});

els.snippetModal.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
        event.preventDefault();
        closeSnippetPalette();
    }
});

if (els.themeAuto) els.themeAuto.addEventListener("click", () => applyTheme("auto"));
if (els.themeDark) els.themeDark.addEventListener("click", () => applyTheme("dark"));
if (els.themeLight) els.themeLight.addEventListener("click", () => applyTheme("light"));

els.settingsToggle.addEventListener("click", () => {
    if (state.settingsOpen) closeSettings();
    else openSettings();
});

if (els.membersToggle) {
    els.membersToggle.addEventListener("click", () => {
        if (state.membersOpen) closeMembers();
        else openMembers();
    });
}

els.mentionsOpen.addEventListener("click", () => openMentions());

if (els.membersClose) {
    els.membersClose.addEventListener("click", () => closeMembers());
}

els.settingsClose.addEventListener("click", () => {
    closeSettings();
});

els.highlightForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    const data = new FormData(els.highlightForm);
    try {
        await api("/api/highlight-words", {
            method: "POST",
            body: JSON.stringify({
                word: String(data.get("word") || "").trim(),
                is_regex: data.get("is_regex") === "on",
            }),
        });
        els.highlightForm.reset();
        await refreshHighlightWords();
    } catch (error) {
        showSendError(sendErrorText(error));
    }
});

function applyAllLogHeight(height) {
    const clamped = Math.max(80, Math.min(window.innerHeight * 0.6, Math.round(height)));
    state.allLogHeight = clamped;
    els.allLogPane.style.height = `${clamped}px`;
    localStorage.setItem("irc_all_log_height", String(clamped));
}

applyAllLogHeight(state.allLogHeight);

els.allLogResizer.addEventListener("pointerdown", (event) => {
    event.preventDefault();
    const startY = event.clientY;
    const startHeight = els.allLogPane.getBoundingClientRect().height;
    els.allLogResizer.classList.add("dragging");
    els.allLogResizer.setPointerCapture(event.pointerId);

    const move = (moveEvent) => {
        const delta = startY - moveEvent.clientY;
        applyAllLogHeight(startHeight + delta);
    };
    const up = () => {
        els.allLogResizer.classList.remove("dragging");
        els.allLogResizer.removeEventListener("pointermove", move);
        els.allLogResizer.removeEventListener("pointerup", up);
        els.allLogResizer.removeEventListener("pointercancel", up);
    };

    els.allLogResizer.addEventListener("pointermove", move);
    els.allLogResizer.addEventListener("pointerup", up);
    els.allLogResizer.addEventListener("pointercancel", up);
});

document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && state.openPopover) {
        setPopover(null);
        return;
    }
    if (event.key === "Escape" && !els.snippetModal.hidden) {
        closeSnippetPalette();
        return;
    }
    if (event.key === "Escape" && state.membersOpen && els.pasteModal.hidden) {
        closeMembers();
        return;
    }
    if (event.key === "Escape" && state.settingsOpen && els.pasteModal.hidden) {
        closeSettings();
        return;
    }
    if (event.key === "Alt") return;
    if (event.target && /^(INPUT|TEXTAREA|SELECT)$/.test(event.target.tagName) && !(event.ctrlKey || event.metaKey)) {
        return;
    }
    const id = shortcutIdFor(event);
    if (!id) return;
    event.preventDefault();
    sendShortcut(id);
});

loadConfig()
    .then(async () => {
        renderTokenState();
        await registerServiceWorker();
        await refreshPushStatus();
    })
    .catch(() => {});

renderTokenState();
refreshSnippets().catch(() => {});
refreshPluginDirectory().catch(() => {});
refreshHighlightWords().catch(() => {});

if (state.token) {
    refreshNetworks()
        .then(() => {
            const network = state.networks[0];
            if (network) return loadChannels(network.id);
        })
        .catch(() => {});
    connectSocket();
}
