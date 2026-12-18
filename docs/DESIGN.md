# Design system

The interface comes from Hyprfeed's "electric editorial" design: Inter
everywhere, true neutral greys, and one accent color spent sparingly; Flaq's
accent is violet, `#5F35F3`. The apps draw it: the desktop app's tokens are
in `clients/desktop/src/palette.rs`, its icons in `clients/desktop/assets/icons/`,
and each view names the part of the design it draws. The server's browser
pages wear the Hyprlab UI kit (below) with Flaq's violet, all but the sign-in
and the pages about the server, which have Flaq's own card (`card.css`,
below). The kit's stylesheets come first, then Flaq's own
in `server/flaq/static/css/`, which hold only what Flaq adds, in this order:
`tokens` (the accent), `base` (the accent behind text, the mark), `pages`
(busy buttons, setup's and a new password's extras), `console` (avatars and settings rows) and `admin`. Their icons are
inline SVG from `icons.py`, drawn from a sprite the page carries once.

## Principles

- **The accent is scarce.** It marks the brand, unread mention badges, the
  "New" line, your own reactions, and the active state (the current nav row,
  chip, focused field, the send button). Used anywhere else it stops meaning
  anything. Messages that mention you take `--highlight`, a warm yellow, so
  they read as "for you" rather than "selected".
- **The conversation is the window.** It fills it; the sidebar, the message
  list and the thread pane each scroll on their own, and the window itself
  never does.
- **Surfaces carry the hierarchy**, not borders and shadows: `--bg` for the
  page, `--panel` for the sidebar and quiet containers, `--surface` for cards
  and dialogs, `--field` for inputs.
- **Motion explains where something went.** A dialog rises a little as it
  opens; the reaction drawer slides open from the reactions it already shows.
  In the desktop app menus fade in a few pixels from where they were opened
  and fade out as they close, side panels slide open, and what the pointer
  changes (a rail icon's corners, its bar) eases with a soft spring instead
  of snapping; nothing pops in or out. Every animation is off under
  `prefers-reduced-motion`, and in the app under Reduce motion.
- **Nothing shifts.** List rows keep their places when a marker hides; the
  settings window keeps its size between sections.
- **Self-contained.** Inter is embedded, icons are SVG, and nothing is loaded
  from a CDN. Turnstile, when enabled on the console's sign-in, is the only
  third-party request.

## Tokens

The desktop app's `Palette` names them without the dashes. The browser pages
take the kit's tokens of the same names, per theme on
`html[data-theme="light"|"dark"]`, and only the accent is Flaq's; the last
three rows are the desktop app's alone.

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

To rebrand, change the accent tokens in `palette.rs`, in both themes (the
dark theme uses a slightly different accent for contrast): `accent`,
`accent-fill`, `accent-ink`, `accent-glow`, and `wash`, which is the accent at
low opacity. In `tokens.css` change `--accent` in both themes and
`--accent-fill`; the kit works out the rest. Then replace the icon files in
`server/flaq/static/img/` and `clients/desktop/assets/img/`, all made from one
artwork.

## The UI kit

The browser pages' look is the Hyprlab UI kit, shared by every Hyprlab app:
the tokens, the type, the controls, the sidebar and its account card, the
dialogs and toasts, and the sign-in, setup and error pages. It lives in
`server/flaq/static/ui/` and `server/flaq/templates/ui/`, copied from Hyprapp
(hyprlab/hyprapp) by `tools/ui-kit.py sync` there, and is never edited here:
`server/tests/test_ui_kit.py` fails when a copy no longer matches `kit.json`.
Its reference, with every token and component, is Hyprapp's `docs/DESIGN.md`,
"The UI kit". The check of code shape and the scan of `url_for()` names skip
it, since it is checked in Hyprapp.

`templates/base.html` links the kit's stylesheets first and Flaq's after them.
Every kit rule is in the `kit` cascade layer, so a rule of Flaq's always wins.
Flaq keeps its own scripts and markup, on the kit's class names, so the kit's
scripts and templates are unused here for now.

Every color is the kit's but the accent, Flaq's violet: `--accent` is
`#5F35F3` in the light theme and `#9D84F5` in the dark, lightened to read as
text there; `--accent-fill`, behind text (primary buttons, chips, the
server's face), is `#5F35F3` in both, with white text on it. The admin
console's rail wears the kit's sidebar: the brand, the sections and the
account card with the public page and Sign out. On a phone it folds into a
bar over the page. Setup and the error pages are the kit's open column, with
no card.

The console's sign-in, the public page and the invite and message links'
pages are Flaq's own: one centered card, with the mark or the server's face,
a name and a line at its head, uppercase labels, tall fields and full-width
buttons. They extend `card_page.html`, which loads `tokens.css` and
`card.css` and none of the kit's stylesheets, so a kit sync never changes
them; only the Inter files are shared.

The desktop app keeps its own tokens in `palette.rs`.

## Type

Inter Variable, 15px body at 1.55. Headings use heavy weights (750 to 850)
with negative tracking (-0.02em to -0.035em). Labels are 11px, 650 to 700
weight, uppercase, tracked +0.07em to +0.09em, in `--muted` or `--faint`.
Long-form text uses `.prose` at 16.5px and 1.72.

## Components

| Component | What it is |
| --- | --- |
| Buttons | Primary (one per view, the accent fill), ghost, and small; a busy button spins and says what it is doing |
| Icon buttons | Square, for a toolbar or a row's actions |
| Fields | A label over the input, a hint under it, an error in a sentence |
| Chips and counts | Small labels, mention counts in the accent, unread counts in grey |
| The server rail | The servers signed in to, like Discord's (`servers.rs`): a face each, a pill for the one on screen, a dot for unread; under the pointer a place's name shows beside it at once, and a right click opens its menu there, both pointing at it with the same arrow (`rail_pop.rs`) |
| The sidebar | The server's name, channels, direct messages and views; the head and foot stay pinned, only the middle scrolls; the foot is your name in a rounded, outlined box of the rail's color, which stays over Account and Server settings |
| Sidebar rows | The chosen one gets the `selected` pill and a short rounded accent bar against its left edge |
| Avatars | A rounded square; initials on a hue from the id when there is no picture, and a presence dot |
| Messages | Grouped under their author's first, highlighted when they name you; a day divider and a "New" line |
| The composer | Writing a message, with `@` and `#` completion |
| Dialogs | In the browser, over a scrim, closed with Escape or a click outside. In the desktop app, a sheet filling the area beside the server rail, dimming nothing, under a bar with a back arrow at its left, the title and the window controls; the arrow or Escape closes it (`dialog.rs`) |
| Settings | A rail of sections beside the chosen one, on the same sheet for the app's settings and a server's |
| Toasts | A confirmation or an error, with an optional action such as Undo |
| Open pages | The browser's setup and errors: the kit's open column; the sign-in and the pages about the server are a centered card |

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
- **The browser pages are few.** `/` is the server's public page, `/setup`
  the first-run wizard and `/admin` the admin console; everything else is the
  apps'.
- **A restart keeps your place.** The app reopens on the servers and the
  conversation it showed, and a half-written message is a draft kept per
  conversation and thread.
- **Keyboard first.** Moving between conversations has keys, the switcher opens
  from anywhere, and focus is always visible (the accent outline).
- **Phones get the same design.** The phone apps will draw the same parts
  for a narrow screen: the sidebar as its own screen, the thread over the
  conversation, settings as a list of sections each with a Back button. The
  browser pages already fit a phone.
- **Encryption is invisible.** No screen mentions keys, epochs or envelopes.
  A person signs in with a password and reads their messages; the rare
  moments encryption shows (a message waiting for another member's app, a
  colleague's security code changing) say what is happening in everyday
  words and what, if anything, to do.
- **Sending feels instant.** A message is drawn the moment it is sent, marked
  as sending, and replaced by the server's copy; a reaction or a save changes
  at once and rolls back if the server refuses.
- **American spelling** in everything the interface says.
