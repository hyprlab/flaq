# Design system

The interface comes from Hyprfeed's "electric editorial" design: Inter
everywhere, true neutral greys, and one accent color spent sparingly; Flaq's
accent is violet, `#5F35F3`. It is hand-written in the stylesheets in `static/css/`,
linked in a fixed order: `tokens` (the fonts and every token), `base` (the
reset, type, icons and controls), `layout` (the shell), `chat` (the
conversation, messages, threads), `composer` (writing, autocomplete, the
message toolbar), `overlays` (dialogs, toasts), `settings`, `pages` (sign-in,
setup, errors), then one per feature: `panels` (channels, people and the list
views), `emoji`, `media`, `search`. Each file's rules may override the ones
before it. Icons are inline SVG from `icons.py`: `{{ icon("name") }}` in
templates, `icon("name")` in JavaScript, which draws from a sprite the page
carries once.

## Principles

- **The accent is scarce.** It marks the brand, unread mention badges, the
  "New" line, your own reactions, and the active state (the current nav row,
  chip, focused field, the send button). Used anywhere else it stops meaning
  anything. Messages that mention you take `--highlight`, a warm yellow, so
  they read as "for you" rather than "selected".
- **The conversation is the page.** It fills the window; the sidebar, the
  message list and the thread pane each scroll on their own, and the page
  itself never does.
- **Surfaces carry the hierarchy**, not borders and shadows: `--bg` for the
  page, `--panel` for the sidebar and quiet containers, `--surface` for cards
  and dialogs, `--field` for inputs.
- **Motion explains where something went.** A dialog rises a little as it
  opens; the reaction drawer slides open from the reactions it already shows.
  Every animation is off under `prefers-reduced-motion`.
- **Nothing shifts.** List rows keep their grid cells when a marker hides; the
  settings window keeps its size between sections; the scrollbar gutter is
  reserved so opening a dialog doesn't move the page.
- **Self-contained.** Inter is embedded, icons are inline SVG, and nothing is
  loaded from a CDN. Turnstile, when enabled, is the only third-party request.

## Tokens

Set on `:root` and per theme on `html[data-theme="light"|"dark"]`.

| Token | Use |
| --- | --- |
| `--accent`, `--accent-glow` | The brand color as text, lines and markers, and its glow. In the dark theme it is lightened to read on dark surfaces |
| `--accent-fill`, `--accent-ink` | The brand color behind text (primary buttons, badges, the send button), the same `#5F35F3` in both themes, and the white text on it |
| `--bg`, `--panel`, `--surface`, `--field` | The four surface levels |
| `--ink`, `--muted`, `--faint` | Text: primary, secondary, tertiary. Each reads at 4.5:1 or better (WCAG AA) on every surface in both themes; a new shade must too |
| `--line`, `--line-strong` | Rules and borders |
| `--wash` | The accent at low opacity: hover and active backgrounds |
| `--selected`, `--hover` | The chosen row in the sidebar, settings and search, and a row under the pointer: a grey a step darker than the panel in the light theme (the accent bar alone marks the choice), the wash in the dark |
| `--scrim` | Behind dialogs and the mobile sidebar |
| `--danger` | Destructive actions and errors; lighter in the dark theme, so it reads at 4.5:1 there as well |
| `--radius`, `--radius-sm` | 14px for cards and panels, 10px for controls |
| `--shadow-1`, `--shadow-2` | Resting and raised |
| `--sidebar-w`, `--topbar-h`, `--thread-w` | Shell dimensions |
| `--chat`, `--msg-hover` | Behind the messages, and a message under the pointer |
| `--highlight` | A message that mentions you, and one jumped to |
| `--online` | The presence dot of someone active |

To rebrand, change the accent tokens in `tokens.css`, in both themes (the dark
theme uses a slightly different accent for contrast): `--accent`,
`--accent-fill`, `--accent-ink`, `--accent-glow`, and `--wash`, which is the accent at low
opacity. Then replace the icon files in `static/img/` (`icon-64.png` for the
tab, `icon-128.png` for the mark in the page, `icon-192.png` and
`icon-512.png` for installing, and `apple-touch-icon.png`, the tile alone on
white for home screens and notifications), all made from one artwork.

## Type

Inter Variable, 15px body at 1.55. Headings use heavy weights (750 to 850)
with negative tracking (-0.02em to -0.035em). Labels are 11px, 650 to 700
weight, uppercase, tracked +0.07em to +0.09em, in `--muted` or `--faint`.
Long-form text uses `.prose` at 16.5px and 1.72.

## Components

| Class | What it is |
| --- | --- |
| `.btn` + `--primary`, `--ghost`, `--danger`, `--block`, `--xs` | Buttons. One primary per view. |
| `.iconbtn` + `--sm`, `--danger`, `.is-busy` | Square icon buttons; `.is-busy` spins the icon |
| `.field`, `.field-label`, `.check`, `.hint`, `.form-error` | Form parts |
| `.seg` | Segmented control over radio inputs, the chosen one in the accent |
| `.theme-picker`, `.theme-chip` | Chip-style radio group |
| `.chip`, `.chip--muted`, `.count`, `.count--accent`, `.title-chip` | Small labels and counters |
| `.shell`, `.sidebar`, `.sidebar-head/-scroll/-foot` | The layout. The head and foot stay pinned; only the middle scrolls. |
| `.navitem`, `.sidebar-label`, `.sidelist`, `.sideitem` | Sidebar rows. `.is-active` adds the `--selected` pill and a short rounded accent bar against its left edge, outside it. |
| `.topbar`, `.context-title`, `.topbar-actions` | The sticky, blurred bar over the content |
| `.searchpill`, `.viewswitch`, `.menu`/`.menubtn`/`.menupop`/`.menuopt` | Topbar controls |
| `.av`, `.presence` | An avatar (a rounded square; initials on a hue from the id when there is no picture) and its presence dot |
| `.sideitem.is-unread`, `.conv-icon` | Sidebar conversations: bold when unread, with a `#`, a lock, or a face |
| `.msg`, `.msg--continued`, `.msg--mention`, `.msg--system`, `.msg-head`, `.msg-body`, `.msg-thread` | A message, grouped under its author's first, highlighted when it names you |
| `.day-divider`, `.new-divider` | The sticky day label, and the line above the first unread message |
| `.msgbar`, `.msgbar-btn`, `.msgmenu` | The toolbar over a hovered message, where the reaction drawer sits |
| `.mention`, `.md-code`, `.md-pre` | Mentions and code in message text |
| `.composer`, `.composer-tray`, `.composer-bar`, `.ac-pop`, `.ac-item` | Writing a message, attachments waiting to go, and autocomplete |
| `.thread-pane` | The thread beside the conversation; over it under 1180px |
| `.msg-body.is-locked` | A message waiting for its key, said plainly; it opens by itself when the key arrives |
| `.unlock` | The one place a person is asked for their password after signing in: a browser that lost its keys |
| `.typing`, `.offline-bar`, `.jump-recent` | Who is typing, the connection being lost, and the way back to the newest messages |
| `.modal`, `.modal--wide`, `.modal-head`, `.modal-body` | Dialogs, built on `<dialog>` |
| `.settings`, `.settings-nav`, `.settings-navitem`, `.settings-head`, `.settings-pane` | The settings window: a rail of sections beside the chosen one; on phones a list that slides into each section |
| `.palette` and its parts | The Ctrl/Cmd+K quick switcher |
| `.toast`, `.toast--error`, `.toast-action` | Confirmations under the topbar, with an optional action such as Undo in the accent: a dark pill in the light theme, a raised charcoal one in the dark, and a red one for an error in each |
| `.about-hero`, `.tech-stack`, `.release-list` | The About section |
| `.auth-card`, `.auth-mark`, `.flash`, `.wizard`, `.wiz-*`, `.error-code` | Sign-in, setup and error pages |

## Interface rules

- **Everyone can use it.** Every control has a name a screen reader can read
  (visible text, or `aria-label` on an icon button), and every field a label;
  a placeholder is not one. Anything tapped on a phone gets at least 24 px.
- **Errors are shown; success mostly isn't.** A failed action always says what
  went wrong, in a sentence, as an inline form error or an error toast. A
  success toast is for actions whose result is not already visible (a saved
  preference, a message saved for later), not for every click.
- **Undo instead of "Are you sure?"** for anything recoverable. A confirmation
  dialog is kept for what can't be undone: deleting an account.
- **Optimistic, then honest.** A toggle updates at once and rolls back with an
  error toast if the server refuses.
- **Every screen has a URL.** The web app lives under `/app`: a conversation
  is `/app/c/<id>`, its thread `/app/c/<id>/t/<thread>`, a message jumped to
  `/app/c/<id>/m/<message>`, and every view has its own path; switching
  screens doesn't reload the page. `/` is the server's public page and
  `/admin` the admin console, each a page of its own.
- **A reload keeps your place.** Refreshing brings back the dialog that was
  open, as it was: the settings section and its scroll, the search query.
  A half-written message is a draft kept per conversation and thread. Every `<dialog>` gets this by default (one with nothing to
  remember simply reopens); `data-restore="off"` opts one out, and a dialog
  with state registers `remember(id, {save, restore})` from `restore.js` in
  its module. Only a reload restores; arriving at the page any other way
  starts clean.
- **Keyboard first.** Moving between conversations has keys, the switcher opens
  from anywhere, and focus is always visible (`:focus-visible` draws the
  accent outline).
- **Phones get the same app.** Under 1180px the thread pane opens over the
  conversation; under 900px the sidebar becomes a drawer; under 700px settings
  goes full screen as a list of sections, each opening with a Back button
  (Escape goes back too), and the formatting buttons fold away.
- **Encryption is invisible.** No screen mentions keys, epochs or envelopes.
  A person signs in with a password and reads their messages; the rare
  moments encryption shows (a message waiting for another member's app, a
  colleague's security code changing) say what is happening in everyday
  words and what, if anything, to do.
- **Sending feels instant.** A message is drawn the moment it is sent, marked
  as sending, and replaced by the server's copy; a reaction or a save changes
  at once and rolls back if the server refuses.
- **American spelling** in everything the interface says.
