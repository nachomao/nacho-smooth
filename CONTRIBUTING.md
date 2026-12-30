# Contributing to Nacho Smooth

English | [简体中文](CONTRIBUTING.zh-CN.md)

> **Attribution:** Nacho Smooth is a fork of **Smooth** (v0.7.1) by **fursonek** ([https://github.com/fursonek/smooth](https://github.com/fursonek/smooth)), licensed under GPL-3.0-only (see [LICENSE](LICENSE)), and maintained by Nacho.

Start by reading [docs/DESIGN.md](docs/DESIGN.md). It is short and lays out the invariants the codebase relies on.

## Building

All you need is [Rust](https://rustup.rs) and the Visual Studio C++ build tools.

```
cargo build -p nacho-smooth-shell --profile fast     builds in seconds, runs like release
target\fast\nacho-smooth.exe --try                   runs beside your taskbar, takes no keys
```

Use `--try` during development. If you do hide the taskbar and something goes wrong, `nacho-smooth --restore` brings it back.

## Before you send a change

```
cargo fmt --all
cargo clippy --workspace --all-targets
cargo test --workspace
```

- Put logic in `core` and cover it with unit tests. Any testable bug fix should include a test that fails before the fix.
- Include a screenshot when changing a view: `nacho-smooth --render home out.png`, in both dark and light themes, plus one in `de` or `ru` where strings run longer. The command also reports any clipped text.
- Keep idle cost at zero: nothing should run while nothing is happening. After changing timers or animations, check CPU usage on an idle instance.
- Anything touching the taskbar must survive `taskkill /F` at any moment.
- Keep `unsafe` confined to `platform`, `compose`, and the few window-handling files in `shell`, right next to the call that requires it.
- Route all UI strings through `tr("…")`. English is the key; translations live in `crates/core/src/lang/`, one entry per line. When a sentence includes a value, write a single string with `{}` instead of concatenating fragments, since word order varies across languages.
- Justify any new dependency. The dependency tree is kept small on purpose.

## Languages

Improving a translation can be a single-line edit in one file, and those PRs are always welcome. To add a new language, copy `lang/pl.txt` and register it under `languages!` in `i18n.rs`. The settings list, Windows language detection, and `--render` will pick it up automatically, and the test suite checks that every key matches the other language files. Header directives at the top of each file:

- `@tags`: Windows locale tags such as `zh-TW|zh-HK`. Only needed when they differ from the filename.
- `@plural`: pluralization rule: `one`, `one-other`, `french`, `latvian`, `czech`, `polish`, `east-slavic`, `lithuanian`, `romanian`, `slovenian`, or `arabic`. See `Rule` in `i18n.rs` for definitions. Keys using `one|many` require the matching number of forms. The number precedes the form, or replaces `{}` when present. In Arabic (six forms), a form without `{}` stands on its own—for example, "two windows" is a single word.
- `@direction`: set to `rtl` for right-to-left scripts. The entire layout mirrors automatically.
- `@digits`: the zero digit (such as `۰`) for scripts that do not use ASCII `0`–`9`. Still write `0`–`9` in translation strings; digits are localized at render time, and follow Windows regional settings when appropriate.
- `@half_days`: AM/PM format for 12-hour clocks, such as `上午{}|下午{}`. Defaults to `{} AM` and `{} PM`.
- `@long_date`, `@month_year`, `@months` (used inside dates), `@months_nominative` (standalone), `@days`, `@days_short`, `@units`.
- `@percent`, `@pair`, and `@first_day`, only where conventions differ: `%{}` in Turkish, `{} : {}` with a non-breaking space before the colon in French, and `1er` for the first day of a month.
- `@add_…`: comma-separated words recognized when adding an event or starting a timer:
  - `@add_short`: abbreviated weekday names that collide with common words;
  - `@add_joiners`: prepositions before a day or time ("on", "at");
  - `@add_at`: joiners that only precede a time;
  - `@add_plain`: words that turn a bare number beside a day or at the end into an hour ("tomorrow at 5");
  - `@add_midday` for 12:00, and `@add_tonight` for this evening ("heute Abend");
  - `@add_half`: adds half an hour after an hour ("y media");
  - `@add_more`: trailing words signaling unsupported compound time expressions ("a las 9 menos cuarto");
  - `@add_endings`: suffixes after a number ("15 te");
  - `@add_months`: short month names beyond the ones above;
  - `@add_ordinals`: suffixes after a day number ("5th");
  - `@add_of`: connector between day and month ("5 de enero");
  - `@add_date_joiners`: connectors used specifically with dates, not general days/times ("no dia 5 de março");
  - `@add_year`: suffix after a year;
  - `@add_articles`: articles after which a short weekday name should be treated as an ordinary word ("the sun", "la mer").
  Omit any directive that does not apply to your language.

Check your work with `nacho-smooth --render settings-general out.png de`, as well as tighter layouts like `quick`, `home`, `settings-bar`, and `settings-ai`. The command prints any strings that got clipped.

## Making a release

1. Add a `## x.y.z` section at the top of [CHANGELOG.md](CHANGELOG.md). That text becomes the release notes and is what users see before updating—stick to headings, bullet lists, and plain sentences, since the in-app viewer renders nothing else.
2. Bump the version in `Cargo.toml` to match, then run `cargo check` so `Cargo.lock` updates too.
3. Commit your changes, tag `vx.y.z`, and push: `git push origin main vx.y.z`.

[The release workflow](.github/workflows/release.yml) verifies all three versions match, runs tests, builds binaries, and publishes artifacts to GitHub Releases (`https://github.com/nachomao/nacho-smooth/releases`), which Nacho Smooth checks automatically in-app.

## Reporting a problem

Include your Windows build (`winver`), how many monitors you use and their scaling factors, and whether the issue also happens with `--try`. If Nacho Smooth crashed, attach `%LOCALAPPDATA%\Nacho Smooth\crash.txt`.

## Licence

Contributions to `motion`, `shapes`, and `compose` are licensed under MIT or Apache-2.0, at the user's option. Everything else is licensed under GPL-3.0.
