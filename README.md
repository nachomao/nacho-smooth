<p align="center"><img src="docs/images/banner.webp" width="100%" alt="Maintainer's desktop with Nacho Smooth: unified bottom Dock in Full liquid full-pane refraction"></p>
<p align="center"><sub>Maintainer's desktop with the unified bottom Dock in <strong>Full liquid</strong> full-pane refraction (captured via a temporary capture mode; normal Full liquid stays hidden from screenshots and screen recordings).</sub></p>
<h1 align="center">Nacho Smooth</h1>
<p align="center">A Windows 11 shell: a floating bar of glass islands, plus a central pill that expands into whatever you need.</p>
<p align="center"><a href="https://github.com/nachomao/nacho-smooth/releases/latest">Download</a> · <a href="#original-work--attribution">Original Smooth</a> · <a href="CHANGELOG.md">What's new</a></p>

<div align="center">

English | [简体中文](README.zh-CN.md)

</div>

> **Original Work & Attribution**  
> **Nacho Smooth** is a fork of **Smooth**, originally created by **fursonek** ([https://github.com/fursonek/smooth](https://github.com/fursonek/smooth)), based on upstream baseline **v0.7.1**, and licensed under **GPL-3.0-only** (see [LICENSE](LICENSE)).  
> Modifications in this fork are maintained by **Nacho** and began on **2026-12-30**. This project is independent and is not affiliated with or endorsed by fursonek (the original author) or Microsoft.

![Dark theme: Start menu expanded above the unified Dock in Half liquid mode](docs/images/dark.jpg)

<p align="center"><sub>Dark theme: Start menu expanded above the unified Dock (<strong>Half liquid</strong> — blurred centre with liquid-refracted edges).</sub></p>

Nacho Smooth replaces the taskbar, Start menu, Alt+Tab, and quick settings. It is a single native Rust executable rendered directly through the Windows compositor—no browser engine, no background service, and no account required.

> **Status: 0.7 (early release).** It works day to day and takes care not to strand your taskbar, but it is still young and has rough edges. Run `nacho-smooth --try` to test it alongside the regular Windows taskbar without changing anything.

*Screenshots note: all screenshots in this README were captured on the maintainer's PC (AMD Ryzen 9 7940H, NVIDIA GeForce RTX 4060 Laptop GPU, 16 GB RAM, 2560×1440@165Hz, Windows 11 Pro for Workstations). Each image is labelled with its actual liquid mode (**Half liquid** or **Full liquid**); Full liquid screenshots were taken using a temporary capture mode, since normal Full liquid mode does not appear in screenshots or screen recordings.*

## What it does

**The bar** uses a **Dock** style by default: each row of widgets—apps, date and weather, memory, CPU, GPU, disks, network, AI plan limits, GitHub activity, screen time, and wallpaper—sits together on a single floating glass plate with dividers between them. Under *Settings → Bar → Style of the bar*, you can switch to **Separate islands** so every widget gets its own piece of glass, or run a single glass strip edge to edge. Drag widgets and apps to reorder them in the center or pin them to either end. Icons magnify under the pointer, windows show live previews you can drag straight to where you want them, and apps asking for attention glow amber. The bar works on every monitor—bottom, top, or vertical on either side—and can auto-hide either always or only when a window touches it. Move the pointer to the screen edge and it unfolds outward from under the cursor; optionally, it can also surface whenever an app wants your attention.

Hover over a media player on the bar to play, pause, or skip tracks right from its window preview. Nacho Smooth shows the controls the player exposes to Windows whenever it can match the app to a single media session. Turn off *Settings → Home panel → Music* to hide these controls.

**Responsive motion.** Icons press down on click and bounce while launching until their window appears. Buttons light up from where you clicked, and islands lift slightly toward the cursor. There is also a calm style without bounces, along with three animation speeds.

**The pill** in the center surfaces whatever is active right now: playing music with a live sound wave, a running timer, your next event, incoming notifications, volume changes, an active microphone or camera, or a login code ready to copy. Click it to open the home panel:

- a media player with seeking, per-player volume, and optional synced lyrics; plus a timer, stopwatch, and focus mode;
- a stash holding your recent clipboard items and any files dropped onto the pill, ready to drag back out into another app;
- a to-do list, notifications, and a calendar. Typing "Dentist at 3 pm tomorrow" is enough to add an event. The pill can remind you a few minutes beforehand, and video calls get a one-click join button. You can also show a secondary calendar underneath the monthly grid—Persian, Islamic, Hebrew, or the Chinese, Vietnamese, or Korean lunar calendar. The first three can drive the month layout as well.

**Clipboard history** opens with <kbd>Win</kbd>+<kbd>V</kbd>: text, links, colours, files, and image thumbnails you can actually see. Type to filter, use arrow keys to pick, and hit <kbd>Enter</kbd> to paste straight into the active field. Frequently used items can be pinned permanently. You can copy text out of images via OCR, or turn any link into a QR code for your phone. Both the history size and retention period are up to you.

**Screenshots** fly into the pill and linger for a few seconds. Drag one directly into a chat or folder, or hover for a closer look and mark it up. Ignore it and it dismisses itself while staying available in your history. Completed downloads can appear in the pill the same way if you enable it under *Settings → Notifications*.

**Glass and liquid modes.** Frosted glass is the default finish; switching to **Liquid** gives every surface thick-glass edges that bend whatever sits behind them like the bevelled edge of a slab of glass. Under *Settings → Appearance → Glass*, when *Glass style* is set to **Liquid** and *Background* is set to **Live**, two independent live-refraction toggles appear:

- **Half liquid** (*"Blurred centre with liquid edges; supports screenshot capture"*): keeps a blurred live background in the middle while refracting live surroundings along the edges. Nacho Smooth stays visible in screenshots and screen recordings.
- **Full liquid** (*"Full-pane liquid refraction; does not support screenshot capture"*): refracts the live desktop across the entire pane, at the trade-off that Nacho Smooth does not appear in screenshots or screen recordings.

The two modes are mutually exclusive—turning one on switches the other off—and you can leave both off.

![Settings → Appearance page showing the Half liquid (on) and Full liquid (off) toggles in Half liquid mode](docs/images/settings.jpg)

<p align="center"><sub><em>Settings → Appearance</em>: <strong>Half liquid</strong> on and <strong>Full liquid</strong> off (shown in <strong>Half liquid</strong> mode).</sub></p>

**Start and search** open with the Windows key: installed apps, Steam games, desktop shortcuts, settings, Windows tools like Device Manager, local files, calculations (including dates like `today + 90`), quick commands (`timer 10`, `yt lo-fi`, `gh rust`), and web search. Right-click an app to pin it, run it as administrator, open its file location, or uninstall it. Search forgives typos—and even Russian typed on an English keyboard layout or vice versa—and prioritizes results you previously picked for the same query. Drag pinned apps to reorder them, or drop one onto another to create a folder. Below your pins sits the full app list, either as a tile grid or an alphabetical list. Start can open from the pill, its own button, or the center of the screen, and web searches use whichever search engine or custom URL you prefer.

**Alt+Tab** displays live window previews. Type to filter, press a number to jump straight to a window, or hit Delete / Ctrl+W to close it.

**Win+Tab** opens Nacho Smooth's own overview: every window on the current virtual desktop flies out from its actual position onto a glass card, with a virtual desktop bar below to switch, add, or close desktops. Click—or use the arrow keys and Enter—to switch, press Delete or middle-click to close a window, and press Esc to back out. It is on by default; turn off *Settings → Shortcuts → Win+Tab* (Task View) to hand the shortcut back to Windows.

**Touchscreens** work natively: tap to click, press and hold for context menus, and flick lists with momentum scrolling. Tapping a text field brings up the Windows touch keyboard and shifts the bar and its panels above it.

**AI plan limits** across all your accounts fit into a single subtle indicator on the bar—one ring per account that drains as usage grows, staying quiet until a limit runs low. Click it to see remaining quota, reset times, and whether your current pace will last until reset. If you want more detail directly on the bar, you can show each service's icon, numbers, account names, and both session and weekly limits together. When you have several accounts, the panel can group them by service. Usage is read locally from [T3 Code](https://github.com/pingdotgg/t3code) (every account you use there, including inside WSL), the Claude desktop app, Claude Code, Codex, Orca, or [any JSON file or URL of your own](#limits-from-anywhere).

**Agents.** If you run multiple agents in T3 Code, the pill alerts you when one finishes, asks a question, or needs permission—clicking jumps straight to that thread. GitHub Copilot sessions (in its app or a terminal), OpenCode, and OpenChamber work the same way. Off by default; turn it on under *Notifications*.

**Quick settings** bring together Wi-Fi, Bluetooth (with device battery levels), sound output, per-app volume, brightness (including external monitors), power mode, a colour picker, night light, and notification-area icons. Choose and reorder tiles under *Settings → Quick settings*, where extra tiles live: dark mode, airplane mode, hotspot, VPN, battery saver, microphone mute, and display projection (like <kbd>Win</kbd>+<kbd>P</kbd>). Whenever a USB drive, memory card, or external disk is plugged in, a row appears to open or safely eject it.

**Keyboard layout** appears next to the status icons automatically once you have more than one language installed—click to open the list, or scroll the wheel to cycle through them. The clock can show seconds and alternate date formats, Bluetooth device batteries can appear as small rings, and anything you don't need can be hidden under *Settings → Islands*.

![Light theme: Quick settings panel expanded above the unified Dock in Full liquid mode](docs/images/light.jpg)

<p align="center"><sub>Light theme: quick settings panel expanded above the unified Dock (<strong>Full liquid</strong> full-pane refraction, captured via a temporary capture mode).</sub></p>

Colours adapt to your wallpaper, with both dark and light themes included. Everything supports full keyboard navigation and exposes names and values to screen readers. Animations turn off automatically when Windows disables them, or whenever you switch them off in Nacho Smooth alone. When Windows enters energy saver mode, Nacho Smooth slows down too—switching to wallpaper-backed glass and pausing continuous motion. If you use a Windows contrast theme, Nacho Smooth adopts its exact palette, replaces glass with solid backgrounds, and draws clear outlines around cards, buttons, and fields.

**Languages:** English, Bahasa Indonesia, Català, Čeština, Dansk, Deutsch, Eesti, Español, Français, Hrvatski, Italiano, Latviešu, Lietuvių,
Magyar, Nederlands, Norsk bokmål, Polski, Português, Română, Slovenčina, Slovenščina, Srpski, Suomi, Svenska, Tiếng Việt, Türkçe, Ελληνικά,
Български, Қазақша, Русский, Українська, العربية, فارسی, हिन्दी, বাংলা, ไทย, 日本語, 简体中文, 繁體中文 and 한국어. Arabic and Persian mirror the entire layout right to left. Nacho Smooth follows your Windows display language by default, or whichever language you pick under *Settings → General*. Fixing a translation or adding a new language is [a small change](CONTRIBUTING.md#languages).

| Keys | |
|---|---|
| <kbd>Win</kbd> or <kbd>Ctrl</kbd>+<kbd>Esc</kbd> | Open Start and search; press <kbd>→</kbd> at the end of your query to reach actions for the selected result |
| <kbd>Win</kbd>+<kbd>1</kbd>…<kbd>9</kbd> | Switch to that app on the bar; hold <kbd>Shift</kbd> for a new window |
| <kbd>Win</kbd>+<kbd>A</kbd> | Open quick settings |
| <kbd>Win</kbd>+<kbd>X</kbd>, or right-click on Start | Windows system tools, terminal, and power menu |
| <kbd>Win</kbd>+<kbd>N</kbd> | Open notifications in the home panel |
| <kbd>Win</kbd>+<kbd>Ctrl</kbd>+<kbd>V</kbd> | Per-app volume mixer and audio output switcher |
| <kbd>Win</kbd>+<kbd>B</kbd> | Focus the first notification-area icon in quick settings, or inside the tray-icons flyout; use arrow keys to move and <kbd>Shift</kbd>+<kbd>F10</kbd> or the Menu key for its menu |
| <kbd>Win</kbd>+<kbd>V</kbd> | Clipboard history; <kbd>Ctrl</kbd>+<kbd>Enter</kbd> copies without pasting, <kbd>Ctrl</kbd>+<kbd>P</kbd> pins an item, <kbd>Ctrl</kbd>+<kbd>Tab</kbd> filters to pictures, text, or files |
| <kbd>Alt</kbd>+<kbd>Tab</kbd> | Window switcher |
| <kbd>Win</kbd>+<kbd>Tab</kbd> | All windows on this desktop, plus virtual desktops |
| Scroll wheel over the pill or status | Adjust volume. Enable *Settings → Bar → Mouse wheel over the bar* to switch virtual desktops over any island instead |
| Middle-click on an app | Open a new window by default. Turn on *Settings → Apps and windows → Middle-click to close an app* to close all of its windows instead |
| Drag a pinned app in Start | Reorder it, or drop it onto another app to make a folder. <kbd>Ctrl</kbd> + arrow keys do the same from the keyboard |
| <kbd>Shift</kbd>+click on an app | Open a new window |
| Scroll wheel over an app | Cycle through its windows or adjust its volume, once configured under *Settings → Apps and windows → Scrolling over an app* |
| Click on an app with multiple windows | Switch to the next window. *Settings → Apps and windows → Several windows of an app* can show all of them instead, or give each window its own icon |
| Drag a window preview | Move that window directly, even onto another monitor; press <kbd>Esc</kbd> to cancel |
| Drop a file onto an app | Open the file with that app. Hover instead to bring its window (or window picker) forward; hover over *Show desktop* to reveal the desktop |
| Drop a program or shortcut between apps | Pin it right there on the bar |
| Right-click | Context menu; <kbd>Shift</kbd>+right-click a notification-area icon to pin, unpin, or close its app |
| <kbd>Shift</kbd>+*Restart* | Restart into Windows recovery options |

Every one of these shortcuts can be handed back to Windows in the settings.

Enable *Settings → Bar → Floating panels* to open Start, search, quick settings, and other panels above the bar without shifting its icons (or below the bar when it sits at the top). Turn it off if you prefer islands to expand in place.

To show the bar only on your main monitor, turn off *Settings → Bar → On every screen*. When the bar appears on every monitor, *Open apps* below controls whether each screen lists all open apps or only the ones with windows on that screen. In multi-monitor setups, *Settings for* at the top of the *Bar* and *Islands* pages lets you configure each monitor individually—whether it has a bar, when it hides, and which islands to omit.

Enable *Settings → Islands → Show desktop* to add a corner button that behaves like <kbd>Win</kbd>+<kbd>D</kbd>: click once to show the desktop, click again to restore your windows, and drag it along the bar to place it wherever you like.

*Settings → Islands → Virtual desktops* displays desktops as dots or numbers. Click one to switch, click the active one to open Task View, scroll to cycle, or right-click to add or close a desktop.

If an open window is missing from the bar and Alt+Tab, check *Settings → Apps and windows → Always show*. Apps that opt out of the taskbar and click-through overlays are listed there—toggle one on to show its windows.

To pin a notification-area icon onto the bar, open quick settings and drag it out, or pick *Pin icons* next to *In the background*. You can also manage icons under *Settings → Islands → Tray icons*, including hiding ones you never need. Pinned icons stay grouped while their apps run; drag individual icons to reorder or unpin them, or drag the group's rim to move the whole cluster. When space runs tight, click the overflow count to see the remaining icons in quick settings. If clicking a tray-only app launches a second instance instead of opening its window, select *Open by its tray icon* in its bar context menu. Turning on *An arrow for the other tray icons* opens unpinned icons in a compact flyout next to the bar instead of inside quick settings.

If notifications appear twice—both as a Windows banner and in the pill—pick one under *Settings → Notifications*: enable *Hide the banners of Windows* to keep only the pill, or set *Show new ones* to *Off* to keep Windows banners. If you disable banners for a specific app inside Windows settings, leave its notifications turned on in the notification center so Nacho Smooth can still read them.

Right-clicking a notification in the pill or home panel mutes that app going forward. If it only alerted you that a window or tray icon flashed, you can ignore flashing alone. Both lists can be managed under *Settings → Notifications*.

## Your taskbar always comes back

Replacing a core piece of the desktop is only acceptable if it can never leave you stranded.

- Your taskbar's exact state is saved to disk **before** anything is hidden.
- A tiny second guard process watches the main one. If Nacho Smooth exits, crashes, or gets killed—even via "End process tree"—the guard immediately restores the Windows taskbar. After a crash, it also restarts Nacho Smooth unless it had been running for less than a minute.
- No system files are modified, nothing is injected into other processes, and administrator rights are never required.
- If all else fails, run `nacho-smooth --restore`.

## Getting it

Download `nacho-smooth.exe` from [GitHub Releases](https://github.com/nachomao/nacho-smooth/releases) (or `nacho-smooth-arm64.exe` for ARM64 PCs), or build from source using [Rust](https://rustup.rs) and the Visual Studio C++ build tools:

```
cargo build --release
```

That produces a single executable at `target\release\nacho-smooth.exe` (or build with `--profile fast` for quick day-to-day testing at `target\fast\nacho-smooth.exe`):

```
nacho-smooth.exe --try        run beside the Windows taskbar, no keys taken
nacho-smooth.exe              run for real
nacho-smooth.exe --install    copy into your user programs with a shortcut
```

You can also install directly from a button under *Settings → General* when running unpacked. The installed binary lives at `%LOCALAPPDATA%\Programs\Nacho Smooth\nacho-smooth.exe`.

Use `--quit` to exit, and `--uninstall` (or *Installed apps* in Windows) to remove Nacho Smooth along with its shortcuts and startup entries. Configuration, to-dos, and other local data live in `%LOCALAPPDATA%\Nacho Smooth`; you can edit `config.toml` by hand and changes apply as soon as you save. On first launch, if `%LOCALAPPDATA%\Nacho Smooth` doesn't exist yet and a legacy `%LOCALAPPDATA%\Smooth` folder is present, Nacho Smooth copies your settings and data across without altering or deleting the old folder. Uninstalling leaves your data alone unless you explicitly opt to delete it. Under *Settings → Privacy*, you can export your settings to a file for another PC or import them back.

A few handy keys in `config.toml`:

| Section & key | Default | What it controls |
|---|---|---|
| `[look] glass` | `"live"` | Glass backdrop (live backdrop is required for live liquid modes) |
| `[look] finish` | `"frosted"` | Glass style; set to `"liquid"` for Liquid glass with thick-glass refracted edges |
| `[look] live_refract` | `false` | **Half liquid** — blurred center, refracted edges, visible in screenshots |
| `[look] full_liquid` | `false` | **Full liquid** — full-pane live refraction, hidden from screenshots |
| `[bar] style` | `"dock"` | Unified floating dock with dividers (can be switched to separate islands in settings) |
| `[general] win_tab` | `true` | Nacho Smooth Win+Tab overview (set `false` to hand Win+Tab back to Windows) |

Existing configs that only set `live_refract = true` migrate automatically to Half liquid on and Full liquid off. If you edit `config.toml` by hand and set both `live_refract` and `full_liquid` to `true`, Full liquid takes precedence.

Requires Windows 11 on x64 or ARM64. Built on build 26300 and used across other Windows 11 builds.

**Updates** are published on [GitHub Releases](https://github.com/nachomao/nacho-smooth/releases). Nacho Smooth checks for new versions in-app and notifies you once per release without installing anything automatically. You can turn update checks off under *Settings → About*.

## What it costs

Measured on a release build, Ryzen 7 9800X3D, Radeon RX 7900 XTX, Windows 11 build 26300 (December 2026):

| | |
|---|---|
| Executable size | 4 MB, single standalone file |
| Startup to visible bar | 120–150 ms |
| Private memory, one 1080p screen | 20 MB; 44 MB after Start loads all apps |
| Private memory, three screens | 26 MB |
| Idle CPU usage | 0.2–0.4% of one core (out of 16), with memory, CPU, and disk islands enabled |
| Guard process | under 1 MB |

The UI sleeps between events, and the Windows compositor handles animations at each monitor's native refresh rate independently. Idle CPU time comes solely from polling system meters every two seconds and animating the sound wave while music plays.

## Privacy

No telemetry and no account. Only one network check is enabled by default—and can be turned off under *Settings → About*: a few times a day, Nacho Smooth checks GitHub (`nachomao/nacho-smooth`) for a newer release. GitHub sees standard request metadata (your IP address and the app's user agent). Every other network feature stays completely offline until you turn it on:

| | |
|---|---|
| Update checks | Nothing about you or your PC, sent to [GitHub](https://github.com/nachomao/nacho-smooth/releases) |
| Weather and air quality | Your city search query, then its coordinates (or your Windows location rounded to ~1 km if you pick that), sent to [Open-Meteo](https://open-meteo.com) |
| GitHub activity | Your public contributions page, once you enter a username |
| Calendars | Only the `.ics` URLs you add |
| Lyrics | Title and artist of each playing track, sent once to [LRCLIB](https://lrclib.net) |
| AI plan limits | Any `https://` URLs you add; Claude Code and Codex talk to their own backends if you enable background checks |

Login codes are read from local Windows notifications, stay in memory, and are never written to disk unless you pin one. Clipboard history—images included—lives strictly in a local folder encrypted to your Windows user account; dragging out or opening an image writes an ordinary file from that point on. Clipboard history can be turned off entirely, and automatically skips items marked private by password managers as well as strings that look like access keys. AI plan limits are read from local files written by T3 Code, the Claude app, Codex, and (if enabled) Orca, plus Claude Code's status line (which you can connect or disconnect in settings). If you opt in under settings, Nacho Smooth can also invoke Claude Code and Codex briefly in the background to query current limits using their own sign-in; Nacho Smooth never signs in anywhere and never reads another program's credentials. Contact avatars in notifications come from Windows' local notification database, which is only queried when the home panel, pill, or login-code extractor needs it.

Because a taskbar replacement sits close to the OS, it sees more than an ordinary app. None of this data ever leaves your PC:

- **Keys.** To handle <kbd>Win</kbd>, <kbd>Alt</kbd>+<kbd>Tab</kbd>, <kbd>Win</kbd>+<kbd>V</kbd>, and volume keys before Windows does, keystrokes pass through [a low-level keyboard hook](crates/platform/src/keys.rs)—which can occasionally trigger antivirus warnings. It tracks modifier state, intercepts only configured shortcuts, and passes everything else untouched; it only reads typed characters while the window switcher is open. Turn off the Windows key, Alt+Tab, volume keys, Win+V, and *Small changes*, and the hook is removed completely. The colour picker uses a temporary hook only while picking.
- **Audio.** While the music waveform is visible, Nacho Smooth samples speaker output and keeps nothing beyond the heights of five bars. It never records from a microphone or camera—it only asks Windows which apps currently have them open.
- **Screen.** Windows renders live window previews directly without handing pixel buffers to Nacho Smooth. Only the colour picker inspects the screen, reading the single pixel beneath the cursor.
- **Other apps' files.** Windows notification history, recent files, new download filenames (if enabled), Steam game lists, and local limit/session files from T3 Code, the Claude app, Codex, Copilot, OpenCode, and Orca. The only files Nacho Smooth modifies are Claude Code's `statusLine` config when you connect it (saving a backup alongside it) and any recent-file shortcut you explicitly remove from the list.

## Several accounts of Claude Code

If you separate accounts with `CLAUDE_CONFIG_DIR`, each one shows up independently and takes its name from its directory—for example, `.claude-work` appears as *Claude work*. Nacho Smooth hooks up one folder automatically; for the rest, copy the `statusLine` block from that `settings.json` into each other config folder. Claude Code running inside WSL works with the same command by pointing to the Linux path and prefixing `WSLENV=CLAUDE_CONFIG_DIR`.

## Limits from anywhere

*Settings → AI limits → Something else* accepts either a local JSON file path or an `https://` URL. Anything that writes this format can put a limit on the bar:

```json
{
  "name": "Budget",
  "windows": [{ "label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200 }]
}
```

`used` is treated as a percentage unless `of` is provided. `resets_at` accepts an ISO date or Unix timestamp in seconds, and `minutes` specifies the window duration; both are optional. For multiple accounts, pass a JSON array of these objects or `{"accounts": [...]}`. Local files reload as soon as they change; URLs refresh every five minutes.

For pay-as-you-go services where there is only a remaining balance rather than a percentage quota, pass `balance` instead of—or alongside—`windows`:

```json
[
  { "name": "API", "balance": 12.40, "currency": "USD" },
  { "name": "Work", "maker": "Claude", "windows": [{ "label": "Spending", "used": 250, "of": 1000, "currency": "USD" }] }
]
```

`currency` can be a three-letter code or a word like `credits`. `maker` tags the provider so accounts from the same service group together. Balance responses from [DeepSeek](https://api-docs.deepseek.com/api/get-user-balance/) and [OpenRouter](https://openrouter.ai/docs/api/api-reference/credits/get-remaining-credits) are parsed directly as returned: a small script that fetches and saves their JSON periodically is all you need. Your API key stays inside your script—Nacho Smooth has no field for API keys, and you should never put one in a URL either. Output from Antigravity's `agy usage --json` is supported in the same way; Nacho Smooth does not invoke it automatically because Google restricts third-party programs from launching it.

## Known limits

- Virtual desktops remain managed by Windows. Both the desktop island and the Win+Tab strip send Windows' built-in shortcuts, which Windows ignores while an elevated (administrator) window is focused. Dragging a window onto another desktop is not supported yet, and three-finger touchpad swipes still open Windows' native view.
- Night light has no public Windows API. Its tile toggles it directly while Windows stores the setting in its current format, and falls back to opening the Windows settings page otherwise. Casting has no public API either, so that tile always opens Windows settings.
- While an elevated window is in the foreground, Windows blocks normal programs from intercepting keys, and certain games behave similarly. In those cases, the Windows Start menu may briefly flash before Nacho Smooth replaces it, and Alt+Tab falls back to Windows.
- A few hardware-dependent features have only been tested against simulated data because the development machine lacks that hardware: laptop battery, laptop brightness, and joining a Wi-Fi network.
- Touchscreens have only been tested on a single machine. Not tested yet: input method editors (IMEs) and exclusive full-screen games.

## The code

| | |
|---|---|
| [`crates/motion`](crates/motion) | Springs that can be interrupted at any point |
| [`crates/shapes`](crates/shapes) | Colours, wallpaper palette extraction, and geometry |
| [`crates/compose`](crates/compose) | Glass, shadows, text, and springs on the Windows compositor |
| [`crates/core`](crates/core) | Platform-independent logic, fully unit-tested |
| [`crates/platform`](crates/platform) | Windows, audio, media, notifications, networking, and taskbar integration |
| [`crates/shell`](crates/shell) | The main shell executable |

See [docs/DESIGN.md](docs/DESIGN.md) for architecture and design rationale, and [CONTRIBUTING.md](CONTRIBUTING.md) if you want to make changes. Programmatic demo scenes live in [`film`](film) (the screenshots in this README are real-machine captures).

## Original Work & Attribution

Nacho Smooth is a fork of **Smooth**, originally written by **fursonek** ([https://github.com/fursonek/smooth](https://github.com/fursonek/smooth)), forked from baseline **v0.7.1** under **GPL-3.0-only** ([LICENSE](LICENSE)). Modifications in this fork are maintained by **Nacho** and began on **2026-12-30**.

## Licence

Nacho Smooth is free software under the [GNU GPL, version 3](LICENSE) (`GPL-3.0-only`). `motion`, `shapes`, and `compose` are dual-licensed under MIT or Apache 2.0 for standalone reuse. Weather data comes from [Open-Meteo](https://open-meteo.com) under CC BY 4.0.

Nacho Smooth is an independent fork and is not affiliated with or endorsed by fursonek (the original author of Smooth) or Microsoft. Windows is a trademark of Microsoft.
