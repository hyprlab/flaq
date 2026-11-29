# Translating

Flaq is translated with gettext. Each part has its own template, written
from the code by `tools/i18n.py`:

| Template | What it holds | Shown in the language of |
| --- | --- | --- |
| `locale/server.pot` | The Messaging Server's pages (setup, the public page, the admin console) and the messages the apps show from it | The browser's, or the app's, as it asks (`Accept-Language`) |
| `locale/desktop.pot` | The desktop app | The computer's (`LC_ALL`, `LC_MESSAGES`, `LANG`) |
| `locale/connect.pot` | Flaq Connect's pages and its console | The browser's |

A translation is `locale/<lang>/LC_MESSAGES/<part>.po`, named by language
code (`de`, `fr`, `pt_BR`). A language is offered as soon as its `.po` is
there. A message it hasn't translated yet, or has marked fuzzy, shows in
English. The command-line output and the gate's and relay's logs stay in
English.

## Translating Flaq into a language

1. `python3 tools/i18n.py init de` starts German's three `.po` files from
   the templates (it needs Babel: `pip install Babel`).
2. Translate them in any gettext editor (Poedit, Lokalize, a web service) or
   by hand. Keep every placeholder as it is: `%(name)s` in the server's
   messages and `{name}` in the apps' are filled in after translating. A
   comment starting `Translators:` above a message says what it is for.
   A message such as `%A, %B %-d` is the layout of a date or a time, as
   strftime writes it: put the parts in your language's order. The names
   of months and days, and the decimal point and thousands separator, come
   from your language's own locale data.
3. `python3 tools/i18n.py update` brings the `.po` files up to new templates
   after the code changes; new messages arrive untranslated, changed ones
   fuzzy.
4. Check your work in a running server with your browser set to the
   language, and in the desktop app started with `LANG=de_DE.UTF-8`.

The apps and Connect build their translations in when they are built; the
server reads them when it starts.

## Writing code that shows text

All text a person reads goes through the catalog, so a new string is
translatable from the start. `tools/check.sh` fails while a template is
behind the code: run `python3 tools/i18n.py extract` and commit the `.pot`
with the change.

| Where | Mark it with |
| --- | --- |
| Python (`server/flaq/`) | `_("Saved")`, `_("Hello %(name)s") % {"name": name}`, `ngettext("%(n)s file", "%(n)s files", n) % {"n": n}`; `N_("Saved")` for a constant, then `_(CONSTANT)` where it is used |
| Templates (server and Connect) | `{{ _("Saved") }}`, `{{ _("Hello %(name)s", name=user.name) }}`, `{{ ngettext("%(num)s file", "%(num)s files", n) }}` |
| JavaScript | `import { _, ngettext } from "./i18n.js"`, then `_("Saved")`, `_("Hello %(name)s", { name: name })`, `ngettext("%(n)s file", "%(n)s files", n)` |
| Rust (desktop app, flaq-core, Connect) | `tr!("Saved")`, `tr!("Hello {name}", name = name)`, `trn!("{n} file", "{n} files", n)`; `tr_noop!("Saved")` in a constant, then `tr_dyn!(CONSTANT)` |

- Mark whole sentences, with placeholders, never pieces joined in code: word
  order differs between languages.
- Plurals always go through `ngettext` or `trn!`: many languages have more
  than two forms.
- Leave out of the catalog what isn't text for a person: ids, keys, paths,
  log lines, the command line's output.
- Add a `Translators:` comment above a message that is ambiguous out of
  context, such as a single word that is both a noun and a verb.

A Rust crate names its catalog with a constant at its root,
`const I18N_DOMAIN: &str = "desktop";`, which `tr!` reads
(`crates/flaq-i18n`).
