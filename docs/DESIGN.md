# How Nacho Smooth works

> **中文摘要（本文全文为英文）：** 本文介绍 Nacho Smooth 的整体架构、模块划分与关键实现取舍。全书围绕五条硬性原则展开——随时可恢复系统任务栏、静置零空转、由 Windows 合成器驱动动画、平台无关逻辑收拢到 `core` 并做单元测试、不向其他进程注入代码。内容涵盖多屏窗口与玻璃/折射渲染、可打断弹簧动画与事件循环、键盘钩子与触屏手势、剪贴板加密存储、托盘与角标转发、AI 额度与通知读取、性能监控以及原子自更新机制。如果你想参与开发或理解某个特性的边界条件，建议在读代码前先看这份文档。

> **Attribution:** Nacho Smooth is a fork of **Smooth** (v0.7.1) by **fursonek** ([https://github.com/fursonek/smooth](https://github.com/fursonek/smooth)), licensed under GPL-3.0-only (see [LICENSE](../LICENSE)), and maintained by Nacho.

This document is the map: how the pieces fit together, which invariants must hold, and the reasoning that isn't obvious from reading the code alone.

## Rules

1. **The taskbar can always be brought back.** Everything that touches it is written assuming the process could die on the very next line.
2. **Nothing runs when nothing happens.** The program sleeps in `GetMessageW`. There is no frame loop, no polling for events that can push notifications, and anything that must be polled (such as CPU load) is polled only while visible on screen.
3. **The compositor drives all motion.** The program declares target values; Windows' own compositor interpolates them on its own thread at each monitor's refresh rate. A busy main thread never makes animations stutter.
4. **Everything independent of Windows lives in `core`** and is covered by unit tests.
5. **No guest code in other processes.** No DLL injection, no in-process hooks inside foreign processes, and no modified system files.

## Crates

```
motion   springs; no dependencies            ┐
shapes   colours, palettes, rectangles       ├ MIT or Apache-2.0, usable on their own
compose  glass, text, small moving parts     ┘
core     settings, dates, search, parsers, which button belongs to which window
platform windows, keys, sound, media, network, notifications, taskbar, tray
shell    state, views, input, and the loop that ties them together
```

`compose` knows nothing about the shell, `platform` draws nothing, and `core` contains no Windows code.

## One screen

Each monitor owns a pair of windows:

- The **showing** window has no redirection bitmap, hosts the visual tree, and lets all clicks pass through. It stays only as deep as the bar, expanding to cover the screen only while a panel is open or animating—so window pickers in other apps still hit your real windows.
- The **input** window is invisible and clipped to the exact region of the islands and open panels, so clicks anywhere else pass straight through to whatever is underneath.

Using one pair per screen regardless of how many islands exist is what allows the pill to morph into a panel without resizing its host window mid-flight: the window already covers the screen from the first frame to the last. When *Floating panels* is enabled, the same pair renders the panel separately while leaving the islands in place.
Neither window ever appears in Alt+Tab, Win+Tab, or "Show desktop".

Live window thumbnails from the window manager (`compose/thumbs.rs`) sit above the painted content.

Per-monitor overrides are stored in `bar.screens` keyed by device path (`util::monitor_names`), since Windows monitor names and indices can change across reboots. Only diffs from the global config are stored, so global changes still propagate to every monitor. A solo monitor always follows the global settings, and if none of the connected screens is configured to show a bar, the primary monitor gets one.

## Glass

A `Glass` visual bundles a backdrop, tint, rim, shadow, and content. Every layer is bound via composition expressions to **five numbers in a single property set**: `x`, `y`, `width`, `height`, and corner radius. Springs animate those five numbers directly. Because no child layer owns an independent size, the parts can never drift apart mid-animation.

There are three backdrops: *live* (blurring windows behind via the host backdrop brush), *wallpaper* (a pre-blurred wallpaper snapshot—the cheapest option that still reads as glass), and *solid* (also used when Windows disables transparency). Windows 10 builds prior to 2004 lack *live* backdrop support and fall back to *wallpaper*. Between 2004 and Windows 11, live backdrop requires an undocumented call (`util::see_behind`).

In power-saving mode (`State::saving`, automatic while Windows energy saver is active), *wallpaper* replaces *live* glass, springs switch to the calm preset, and continuous animations stop (no audio waveform, no scrolling titles). Windows notifies us when power saving starts and ends—we never poll for it.

Under a Windows contrast theme (`State::contrast`), all colours come directly from the system theme, glass becomes solid with no shadow, and `Palette::edge` is set so `Ui::plate` and `Ui::chosen` draw clear outlines where subtle fills would disappear.

A live backdrop only samples what sits behind the *window*, never other glass layers inside the same window. Menus opening over panels therefore insert a second blur pass between the backdrop and tint (`Glass::over`).

Windows only redraws a live backdrop when something in front of it changes. After a panel closes, islands underneath could stay stale grey until hovered, so we briefly pulse an imperceptible veil over them (`Glass::freshen`).

Every surface shares one of three global finishes (`look.finish`): *Original* (`Classic`) keeps a plain tint and border; *Frosted* (default, `"frosted"`) adds vibrant saturation, gentle luminosity compression via `ColorMatrix`, tileable micro-grain (`Border` wrap), a soft top sheen, and a clean outer hairline without stacking extra heavy blur onto DWM's pre-blurred backdrop; *Liquid* (`"liquid"`) adapts to the active backdrop (`look.glass`, defaulting to `"live"`):

- With `look.glass = "wallpaper"` (or power-saving fallback), it runs the Snell's Law rounded-rectangle SDF optical refraction engine (`compose/liquid.rs`) over the unblurred desktop wallpaper.
- With `look.glass = "live"`, two independent, mutually exclusive toggles appear under *Settings → Appearance → Glass*: **Half liquid** (`look.live_refract`, default `false`) and **Full liquid** (`look.full_liquid`, default `false`). Both may be off, in which case Liquid uses the live DWM `HostBackdropBrush` with an airy tint, diagonal specular catchlight, and outer hairline (zero screenshot impact).
  - **Half liquid** (`look.live_refract = true`, `look.full_liquid = false`) keeps a live `HostBackdropBrush` blurred center while refracting live desktop surroundings along the curved edges via DXGI Desktop Duplication (`platform/capture.rs`), using `WDA_NONE` so Nacho Smooth stays visible in screenshots and screen recordings (masking out its own surfaces to avoid self-capture feedback).
  - **Full liquid** (`look.full_liquid = true`, `look.live_refract = false`) applies DXGI live refraction across the entire glass pane and sets `WDA_EXCLUDEFROMCAPTURE` to prevent self-capture, trading away screenshot and screen-recording visibility.
- Turning one toggle on automatically turns the other off. Legacy configs that only set `live_refract = true` migrate to Half liquid on and Full liquid off; if a hand-edited `config.toml` sets both `live_refract = true` and `full_liquid = true`, Full liquid takes precedence.

Liquid glass models a thick slab with a rounded squircle profile. Its curved rim bends what lies behind it using Snell's law—blue slightly more than red—and steeper bevels reflect more of the surrounding scene sampled from a small blurred copy. Light enters from the top left and exits at the bottom right. Low surfaces like a dock use a narrower rim than taller cards because icons and text occupy most of their area; rim width interpolates smoothly with height so nothing jumps when an island expands into a panel (`Optics::new`).

Live refraction stays entirely on the GPU from desktop capture to composition surface (`compose/prism.rs`, sharing the capture device that already exists). It mirrors the exact optics of `compose/liquid.rs`—verified by tests—and shades the refracted glass regions (the curved rim in Half liquid, or the full pane in Full liquid). While glass is animating, it renders once per display frame (`jobs::Frames` waits on vblank); when still, it checks the desktop 30 times per second. Because Windows flags dirty regions even when only we drew—and flags an entire window when a small piece changes—the GPU first counts differing pixels and skips redrawing if zero pixels changed. Without that check, the glass would redraw itself in an endless feedback loop.

## Movement

`motion` parameterizes springs by angular frequency and damping ratio, keeping an exact analytical model of every active spring. When an animation is interrupted, the model computes exact instantaneous position and velocity so the next spring starts cleanly from there—avoiding compositor readbacks, which would always be a frame stale.

A Start folder uses its own sheet. It expands out from its icon's position in the scrolled grid using the panel spring and returns using the retreat spring. The sheet stops accepting clicks as soon as closing begins. Reopening the same folder mid-close reuses the existing sheet and reverses its springs and fades.

In dock style, an island leaps directly into its panel like an app opening from its icon (`Surface::leap`). It detaches whole from the dock and expands a moment later, with independent springs for position and size. Its prior bar appearance is painted once more onto the new glass and blurs out while the panel content comes into focus; both stay locked to the glass width throughout (`compose/haze.rs`). `Surface::land` runs the exact reverse, and either transition can reverse mid-flight. The island's slot in the dock stays empty while the panel is open and refills only once the panel lands back. The blur effect lives on its own layer, which is torn down as soon as motion settles.

Measured empirically (the official docs say otherwise): what Windows spring animations call `Period` is actually `1/ω`, not a full oscillation period.

Three independent motions live on dedicated visual layers so they never have to coordinate with each other:

- Each island sits inside a *carrier* (`compose/play.rs`) that moves it off the screen edge and back. Islands launch outward from the cursor: delay increases with distance from the pointer, while closer islands start smaller with lighter damping so they swing further—giving the bar its fuller bloom near the cursor. Calling a carrier back mid-flight reverses it smoothly in place. Right before hiding, the bar lifts slightly (most near the cursor) purely via initial launch velocity, so hiding finishes just as fast.
- Each app icon uses two nested visuals: the outer visual slides along the bar and magnifies under the pointer via an expression; the inner visual squashes on click and hops on launch.
- Button highlights squash on press, and a circular ripple clipped to the button expands from the click point before being discarded.

To snap an animated property *immediately*, we start a 1 ms animation (`glass::put`). Simply stopping the previous animation and setting the static value looks right most of the time but occasionally breaks: the compositor skips assigning a value it thinks is already current, unaware of where an active animation left it. For the same reason, we never start a spring whose start and target values are equal.

When Windows disables animations—or `look.animations` is turned off—values snap immediately and only short fades remain.

## Painting

A view is a plain function `fn(&mut Ui)`. In a single pass, it paints itself and records its interactive geometry: clickable hit targets with their actions and accessible names, plus dynamic elements (progress bars, waveforms, carets, scrolling text). That record drives hit testing, keyboard focus, hover highlights, and screen readers. There is no separate retained widget tree that can drift out of sync with what is drawn.

Every state change maps to a topic bit. Incoming messages set topic bits, and a surface only repaints if it subscribes to at least one dirty bit. Long lists are painted in virtualized strips near the visible viewport only.

Direct2D renders into composition surfaces using WARP (Windows' software rasterizer). Our surfaces are small and change infrequently, and on the development machine merely initializing a hardware D3D driver pushed memory from 31 MB to 110 MB. Blur, springs, and compositing still run on the GPU via the Windows compositor regardless. Because the rendering device can be lost at any time, every resource on it is rebuilt cleanly on demand.

App icons are extracted directly from their backing executables or icon files. The standard shell API (`IShellItemImageFactory`) caches every icon it touches at 256×256 inside the shell for the lifetime of the process—costing 48 MB across ~230 apps. If an executable embeds no icon resource, we ask its live window for one (and do the same for shortcuts pointing to it).

## The loop

```
wait → window procedures write events into a queue → events and messages from
threads change the state and set topics → repaint what cares → publish names
for screen readers → wait
```

Window procedures only enqueue events and return. Nothing re-enters application logic halfway through a state mutation, allowing a single mutable `App` with no locks.

Four lessons learned the hard way:

- Wait in `GetMessageW` with a timer, not `MsgWaitForMultipleObjects`: the compositor dispatches its updates from inside `GetMessageW`.
- `GetMessageW` handles *sent* messages without returning, so any event enqueued during a sent message must be followed by a posted wake-up message.
- The dispatcher queue controller must stay alive for the full lifetime of its thread.
- Never touch the compositor during a no-op tick—every touch forces it to render a frame.

Slow or blocking work (disk I/O, networking, icon loading, audio, media) runs on dedicated worker threads and reports back via messages. User data is serialized sequentially by a single writer thread (`Writer` in `core/store.rs`), which the main thread joins only on exit.

## Keys

The low-level keyboard hook runs on its own thread and executes only a minimal state machine (`platform/keys.rs`, unit-tested key by key). Because Windows silently uninstalls hooks that exceed its timeout, no slow work is allowed there. The state machine reconciles its tracked modifier state against actual OS key state, since key-up events can vanish behind the lock screen or UAC prompts. A key release is always routed to the same destination as its key press—otherwise Windows could see Ctrl go down without coming up, leaving it stuck across the entire desktop.

The key above Tab is matched by scan code rather than character, since its symbol varies by keyboard layout. Combined with Alt, it cycles through windows of the foreground app—but only when enabled, because Japanese IMEs and some editors rely on that shortcut.

Windows opens its own Start menu whenever Win is released with no intervening key, so we inject an unassigned dummy key to suppress it. While certain games are running (even minimized), Windows blocks synthetic keys from other processes. We test injection when Win goes down inside a game—and outside a game once Windows has rejected a key, until injection succeeds again. We don't inject unconditionally on every press because other apps observe the dummy key too (for example, Telegram used to swallow the next typed letter). When injection fails, we swallow Win completely so Windows never sees it go down, and the shell handles standard combos like Win+E itself (`Key::Native`). Inside a game, we only intercept bare Win and Alt+Tab, leaving everything else to Windows. Full-screen Store apps and small always-on-top Store apps refuse to yield focus to non-system windows, so Alt+Tab is handed to Windows there too.

The hook receives nothing while an elevated (administrator) window is focused, and some games behave the same way. In that case Windows opens its own Start menu regardless of what we do—but it still broadcasts foreground window changes. When Windows' Start comes to the foreground and the Win key is configured as ours, we dismiss Windows Start via its own button command and open ours (`shell/start.rs`). Because Windows holds keyboard focus exclusively while its Start is open, dismissing it first is mandatory. If our Start was already open, the keypress meant to close it, so we leave it closed. Win+E, similar shortcuts, and Alt+Tab stay with Windows in that situation.

Users who prefer Windows' native Start menu can enable it: the hook then leaves Win and Ctrl+Esc alone, nothing gets dismissed, and clicking our Start button sends Ctrl+Esc (since a hidden taskbar may ignore its own toggle command).

Not every volume change originates from a keyboard key. A touchpad volume gesture goes straight to Explorer, which displays its system OSD bubble. When that OSD window appears at the same moment volume changes, we hide it and show the pill instead (`core/bubble.rs`). If only one happens without the other—such as an app adjusting volume on its own—we leave it alone.

Laptop brightness keys never reach normal applications at all, and by the time Windows notifies us of a brightness change its OSD bubble has already flashed on screen. `platform/indicator.rs` therefore keeps that OSD window transparent whenever the pill owns brightness display. When the window opens alongside a brightness change, we close it and let the pill speak; otherwise it's displaying something else (like airplane mode) and becomes visible 150 ms later. Automatic brightness changes spawn no OSD window and trigger no pill alert. Both the guard process and `--restore` reset the window's visibility.

## Fingers

Touch input arrives as pointer messages and is never translated into fake mouse events—a mouse cursor would linger where the finger lifted, leaving hover highlights and previews stuck open. Touch gestures are resolved once in `core/finger.rs`: tap clicks, press-and-hold right-clicks, horizontal drags on the bar or sliders scrub, and vertical drags scroll. Flicked lists coast on a spring whose stiffness is derived from launch velocity and remaining travel, preventing both liftoff jerks and overshoot past the end. Pen input still passes through as mouse input.

Auto-hidden surfaces that would normally retreat when the mouse moves away (such as a bar summoned from the screen edge) linger for four seconds after touch interaction.

Tapping a text input triggers Windows' touch keyboard. While it covers the bottom of a monitor, we shrink that monitor's working height until focus leaves the field so the bar and its panels shift cleanly above the keyboard. In other apps, Windows manages the touch keyboard itself and provides no public API to query it.

## The language of the keyboard

Windows tracks keyboard layouts per thread, so the indicator reflects the thread currently receiving input (`platform/keyboard.rs`). That isn't always the thread owning the top-level window: Store apps live inside a shared host frame, and console windows report the attached program's thread; for consoles, the IME window knows the real layout.

Windows broadcasts no universal message when the keyboard layout changes. Our keyboard hook hints after layout-switching shortcuts, the shell hook delivers `HSHELL_LANGUAGE`, and foreground window changes trigger a refresh too. Each time, a dedicated thread checks twice—at 60 ms and 240 ms. Reading an IME's conversion mode (such as あ vs A) requires querying the target window directly; that query times out after at most 100 ms and only runs for languages that use an IME.

## Batteries of devices

Windows stores battery percentages for Bluetooth headsets and any device exposing the Bluetooth Battery Service as a PnP device property maintained by its driver. Reading that property never wakes or queries the device over the air. `core/bluetooth.rs` maps each battery node back to its Bluetooth device via shared container ID, falling back to name matching when no container ID is present. Levels are read whenever quick settings opens. When battery rings are enabled on the bar, we also subscribe to device arrival/removal events and refresh every ten minutes; with rings disabled, no listener runs. Proprietary battery reporting (commonly sent over custom USB dongles) is invisible to Windows and not shown.

## Sticks and disks

`platform/drives.rs` enumerates ejectable storage: removable drives with media inserted, plus fixed disks connected over USB or FireWire, always excluding the Windows system drive. It refreshes on drive-letter changes and when quick settings opens, requiring no elevated privileges. Ejection asks Windows' device manager to eject the entire physical device along with all its drive letters. Cards in a card reader are locked and dismounted instead, so the reader itself doesn't vanish from the system. If Windows refuses because a file is open, the pill relays the error.

## Music in the pill

Hovering over playing music in the pill reveals transport controls after a 140 ms delay so a passing cursor doesn't jitter the layout. The pill holds its current width (`state::Keys`) until the pointer leaves—even if the next track has a different title length—so the controls and neighboring islands don't shift out from under the cursor.

Synced lyrics (`core/lyrics.rs`) stay off until explicitly enabled. When on, we query lrclib.net once per song shortly after playback starts and cache the result in memory. Only entries matching the track's duration are accepted so timestamps stay accurate. A timer schedules the next lyric line only while lyrics are actually visible, and all lines share a consistent width in the pill.

## Handing on the keyboard

Start requires keyboard focus, making our window the foreground window whenever an app is launched from it. Windows grants the newly launched process permission to take foreground focus, but revokes that grant on the very next input event—including releasing the Enter key. An already-running browser never received the grant at all, causing its new window to pop up behind or without keyboard focus. Any launch action therefore registers an expectation (`App::expect`), and the first newly created window—or first window that flashes because Windows blocked it from taking focus—is explicitly brought to the foreground by us. If the user has already focused something else in the meantime, we do nothing. If no window appears, keyboard focus returns to whichever window held it before Start opened.

## What was copied

`core/stash.rs` manages the history index and `shell/clips.rs` handles clipboard operations. Copied images are stored in their original format, each inside its own folder named after the image hash—deduplicating identical copies while letting the file keep a clean, meaningful filename whenever dragged into another app. Default capacity is 60 images and 150 non-image entries (configurable), excluding pinned items. Expiration by age ticks on the minute boundary alongside the clock, so it adds no extra timer.

The history file and saved images are encrypted with Windows DPAPI for the current user (`platform/vault.rs`), protecting them from other local accounts or someone pulling the drive into another PC (though not from processes running as the same user). Unencrypted files from older versions remain readable. Once an image is exposed to another app—dragged out, opened, annotated, or shown in Explorer—it is decrypted into an ordinary file permanently, since we cannot know how long the target app will keep reading it. A corrupted index is set aside as `stash.bad`.

Text matching access keys, tokens, or private keys is automatically skipped (`core/secrets.rs`). Patterns are intentionally few and strict so commit hashes, URLs, and articles about passwords aren't dropped. Image OCR runs locally via Windows' built-in OCR engine (`platform/ocr.rs`), and QR codes are generated by `core/qr.rs` at the lowest error-correction level up to 858 bytes—beyond that, modules become too dense for phone cameras.

Pasting is staged rather than instantaneous: we write the item to the clipboard, return focus to the previous window, and only synthesize Ctrl+V once that window has held focus briefly and *every key is released*. Sending Ctrl+V while Enter is still held down causes key repeat in the target window—which in a chat app sends the message prematurely. If the target window never regains focus or runs elevated, we leave the item on the clipboard and let the pill say so.

Browsers drag images as virtual filenames and memory streams alongside their URL; email clients do the same for attachments. Anything carrying an image filename is read immediately on drop (`shell/drop.rs`), up to 64 MB, before the source app tears down the drag payload, and stored just like a copied image. If reading fails, the URL is kept instead.

An image is classified as a screenshot if it comes from a screenshot tool or arrives right after a screenshot hotkey, flying from the cursor into the pill. While the Snipping Tool editor is focused, every markup stroke re-copies the image; we replace the previous entry so only the latest version stays.

A browser download is considered finished when a temporary filename such as `.crdownload` or `.part` is renamed to its final name. While enabled, a background thread blocks on directory change notifications (`platform/downloads.rs`) without polling. Clicking the pill opens regular files, whereas executables only reveal their containing folder.

Windows runs OLE drag-and-drop inside its own modal loop until the mouse button releases. We run that loop on a separate thread (`shell/take.rs`) that mirrors mouse state from ours, keeping the bar responsive during drags. Only copy operations are offered so external apps can never move or delete files out of the stash. We render the drag thumbnail ourselves—Windows only draws one over cooperating drop targets and none in transit—tilting it back against motion and animating unaccepted screenshots back into the pill.

## Taskbar

1. `hide` persists the taskbar's current state to `taskbar.txt`, enables Windows auto-hide, and sets the taskbar windows completely transparent (which also makes them click-through). While `taskbar.txt` exists, there is state to restore. Crucially, the taskbar windows remain *shown* from Windows' perspective—hiding them outright breaks keyboard-layout switching in third-party apps. A window property records our changes and the prior state on each window.
2. The guard process waits for the main process to exit for any reason and restores the taskbar. It is spawned via a short-lived intermediate launcher that exits immediately, detaching the guard from our process tree so "End process tree" cannot kill it. If Explorer is down at exit time, the guard retries for up to ten minutes. After a crash, it restarts Nacho Smooth unless it crashed within a minute of launch or crashed three times in a row within an hour—in which case the Windows taskbar stays restored.
3. If both main and guard processes somehow die, the next startup (or `nacho-smooth --restore`) picks up `taskbar.txt` and restores everything.
4. Release builds compile with `panic = abort` because unwinding tables accounted for a third of the binary. Individual worker threads terminate in place on panic so one failing feature doesn't bring down the shell (each thread is named for diagnostics). A panic on the main thread flushes files, restores the taskbar, and exits so the guard takes over (`panicked` in `shell/main.rs`).
5. When Explorer restarts, it broadcasts `TaskbarCreated` and we hide the new taskbar again—only re-applying auto-hide if it isn't already set, because setting it forces Explorer to re-layout and sometimes flash a taskbar back into view.

Any call into Explorer can block indefinitely if Explorer hangs. A dedicated `taskbar` thread absorbs those calls so the UI posts requests and moves on. On shutdown, we wait up to two seconds for it and leave any remainder to the guard.

The bar reserves screen space as a standard AppBar so maximized windows stop above it. The reserved height tracks the configured edge gap, notifying windows only once the gap slider stops moving. Auto-hidden bars reserve nothing. Because Explorer occasionally drops AppBar registrations silently, our two-second check (see *Hiding*) also verifies the work area and re-registers up to five times in a row.

Windows usually resizes maximized windows to match a changed work area, but not reliably—it sometimes leaves them stranded with a gap or tucked behind the bar. Whenever the work area changes (including on exit and after a guard crash recovery), we shift any window that exactly matched the old work area by the delta on each edge (`layout::follow_room`), leaving full-screen windows untouched.

By default the bar uses dock style (`bar.style = "dock"`, under *Settings → Bar → Style of the bar*): each row sits on a unified glass plate with dividers between islands. `layout::plates` computes plate bounds from island positions and merges adjacent rows that would touch. Islands on a dock use `Glass::bare` and move as one unit: the whole plate slides off-screen together, individual islands don't lift on hover, and panels always open beside the plate instead of tearing it apart. Dragging an island restores its individual glass until dropped. The alternative mode—*Separate islands*—is what the rest of this document calls the bar.

A full-width glass strip can also sit behind the bar from edge to edge, either always or only when a window is maximized. Its height matches the reserved AppBar strip exactly so no sliver of desktop leaks between the bar and a maximized window. Islands on the strip drop their own glass, shadow, and rim (`Glass::bare`) and center vertically; an island expanding into a panel regains its glass while open. The strip disappears next to full-screen windows, isn't constructed at all when disabled, and supersedes dock plates when active.
When our tray host forwards an AppBar message to Explorer, it reallocates the shared `APPBARDATA` block in Explorer's process and copies Explorer's updated rectangle back, keeping in-process, elevated, and third-party AppBars working without spawning helper processes.

Windows queries every shell hook for a window's minimize target (`HSHELL_GETMINRECT`) with a tight timeout. Because the main thread might be busy or waiting for a frame, the shell hook runs on its own thread (`win::listener`), answering with cached icon rects from the bar and passing everything else through. Windows still drives the minimize animation itself.

## The profiles of a browser

Individual browser windows can carry distinct AppUserModelIDs. For every profile beyond the default, browsers append a suffix after a dot along with the profile's display name, icon, and launch command (`RelaunchCommand` and sibling window properties). `wins::profile` reads those properties so each profile gets its own button on the bar. Pinned or hidden profiles are saved in `bar.profiles` since their properties can't be queried when no window is open. Screen time still rolls up under the browser itself.

## Windows that are left out

An app can remove its window from the taskbar via `ITaskbarList::DeleteTab`, which also stamps the `ITaskList_Deleted` property on it. Explorer maintains a private internal list nobody can read, so the two occasionally disagree. `wins.rs` records why a window would normally be excluded, and `shown` in `core/tasks.rs` decides visibility—keeping it hidden unless its app is listed in `always_show`. Click-through overlay windows follow the same rule. Tool windows and owned child windows are never listed.

## Hiding

Each screen's bar visibility is one of four states (`Side` in `shell/overlay.rs`): full bar, pill only, centered panel only, or completely hidden. A pure function computes it from whether the bar is suppressed (full-screen window, auto-hide setting, or a window encroaching on it), whether the cursor summoned it, whether a panel is open, and whether the pill has active content.

- When the pill surfaces alone, it takes the center of the screen (or whichever end of the bar it belongs to) and glides smoothly into its row slot if the full bar follows.
- When configured to show nothing at rest, the pill leaves the row entirely (`State::pill_away`). It slides in from the edge once neighboring islands begin making space, and opening its panel brings it back for as long as the panel stays open.
- When completely hidden, the showing window is hidden too so Windows can promote videos and games to direct scanout. Leaving the optional thin indicator line keeps the window alive, though never over full-screen content.
- The input window retains a 2-pixel trigger strip along the screen edge. Touching it lights up immediately and unfolds the bar 30 ms later; the bar retreats once the pointer moves 80 units away. On the top and right edges, the strip stops short of the window-button corner.
- If enabled, the bar also surfaces whenever an app requests attention (`State::alerts`, the same flag that turns the indicator line amber) and stays visible until cleared—except over full-screen windows or in Do Not Disturb mode.
- Full-screen windows own their screen edge with no trigger strip: videos put playback controls there, and many games let the hidden cursor wander while turning the camera. Monitors not covered by the game remain interactive.
- In Xbox mode, every screen counts as game-covered and the bar reserves no space. Windows notifies us when Xbox mode starts and ends.
- Hovering over "Show desktop" triggers the same Windows peek effect as window-preview peeking when enabled.
- "Show desktop" raises the desktop in front of full-screen apps without minimizing them; anything behind the desktop does not count as covering the screen.
- Screenshot overlays cover everything, including the bar, and don't belong on the taskbar. The bar stays put beneath them rather than hiding and reappearing on every screenshot.
- The narrow gap between an island and the screen edge counts as part of that island. Since the pointer that summoned the bar is already at the edge, it lands immediately on a clickable target.
- To detect windows approaching the bar, Nacho Smooth listens for move/resize completions globally, plus live position changes only from the foreground window's thread (listening globally fires for every moving object, including the cursor). A fallback scan runs every 2 seconds, dropping to every 30 seconds while the screen is off or locked.

## Rows

The bar is split into three rows of islands: center, left end, and right end (`bar.order`, `bar.left`, `bar.right`; each island belongs to at most one). `core/layout.rs` positions all three.

- The center row stays centered regardless of what sits at the ends, yielding only when an end row needs the room so rows never overlap.
- When horizontal space runs tight, the app strip shrinks first (down to four icons). Next, islands drop out—read-only meters before interactive islands, starting with whichever sits furthest from the pill. The pill, apps, and clock never drop.
- A panel opening from an end island expands toward the center and only nudges islands it actually touches.
- A dragged island snaps to the slot closest to the pointer (`drop_at`), computed purely from cursor coordinates rather than live shifted positions—otherwise wide islands would oscillate back and forth.
- Clicking in the outer screen corner targets the adjacent end island.

## An upright bar

On the left or right screen edge, the bar is as narrow as it is tall horizontally, with its rows stacked vertically. A single coordinate adapter—`Edge` and `Seat` in `core/layout.rs`—maps abstract axes (position along the edge, length, offset from the edge, depth) to `x` and `y` at the very end, giving us one bar implementation instead of four. Switching edges recreates the windows cleanly (`App::start_over`).

- Text is never rotated. `Flow` in `views/bar.rs` lays out island children horizontally or vertically as needed, with dedicated vertical variants where reflow alone isn't enough. Meters switch to compact form and text labels beside app icons are omitted.
- Inside a vertical column, the pill uses a compact shape. When it has something to display, it expands horizontally out over windows in its standard form (`State::pill_lies`) without shifting its neighbors. Ongoing items like music or timers stay expanded for 3.5 seconds on update and while hovered; when another panel is open, the pill stays compact.
- Because a vertical column cannot expand cleanly in place, all panels open beside it, unfolding from their island and collapsing back into it.

## From right to left

Right-to-left languages (`@direction = rtl`) mirror the entire UI automatically with no extra setting. Views themselves remain completely LTR-agnostic, laying out from the left as usual while two layers mirror the result:

- The painter mirrors drawing coordinates (`Painter::at`) and assigns text direction per run: strings with Arabic or Hebrew letters flow RTL, everything else flows LTR, and mixed embedded names are handled by DirectWrite.
- `Ui::done` mirrors the recorded hit-test tree once (clickable, draggable, scrollable, and editable regions). From there on, hit testing, keyboard focus, animations, and screen readers all agree with what is on screen.

Directional chrome flips automatically: sliders fill from the right, scrollbars sit on the left, graphs place the newest sample on the left, menus open to the left of the pointer, and back/forward arrows swap. Culturally invariant elements stay unmirrored via `Ui::fixed`: images, circular rings, clock times, QR codes, verification codes, media transport buttons, and track progress bars.

- Horizontal bars mirror just like the Windows taskbar: the first group starts at the right edge and the clock sits on the left. Stored config order stays unchanged so switching languages doesn't scramble settings—the UI simply labels the first group as the right group, and `layout::mirrored` informs the few places that reason along the bar axis. Vertical bars remain on whichever edge the user picked, mirroring only their internal contents.
- Arrow keys follow text direction inside input fields (based on the first strong character) and visual layout along rows. Win+arrow shortcuts and directional monitor navigation always mean physical screen direction.
- Digits follow the Windows region (`util::zero_digit`) whenever the region matches the UI language, or fall back to `@digits` from the language file. The painter substitutes digits on draw—either standalone or next to Arabic letters—so internal logic always deals in ASCII `0`–`9`. Typed and copied text keeps its original digits.

## Moving windows

Hovering over a window preview can peek at the full window if enabled. Windows exposes no public API for this, only `dwmapi` ordinal 113 (`wins::peek`). Peeking ends whenever previews close, and the guard cleans it up if the target app exits.

Dragging a preview off the bar detaches it into a floating card (`Overlay::haul`) that tracks the cursor directly with no spring across every monitor it touches, with each monitor drawing its own slice. A drop outline previews the destination; no outline means dropping cancels (over the bar, over the preview's origin, or on the same monitor for an already-maximized window).

`wins::landing` computes the target rectangle from the window's current state and `wins::move_to` applies it. Normal windows keep their logical size scaled for the destination monitor's DPI, ignoring invisible resize borders. Maximized windows are restored first because Windows otherwise pins them to their current monitor. All window moves are posted asynchronously rather than sent synchronously so a hung app can never freeze the bar.

The live thumbnail is repositioned in place rather than re-registered, avoiding flicker on every mouse move.

## All windows at once

Win+Tab (`App::overview`, enabled by default via `general.win_tab` under *Settings → Shortcuts → Win+Tab* / Task View) stacks three layers. At the bottom, underneath the bar, lies the *deck* (`shell/deck.rs`): a blurred desktop backdrop, a `Glass` card with title for every window, and the glass strip for virtual desktops. Above that sits an ordinary full-screen surface (minus the bar) with bare glass holding all interactive hit targets, so mouse clicks, keyboard navigation, and screen readers behave like any other panel. On top sit the live DWM window thumbnails. `core/overview.rs` computes the card layout.

The real windows remain untouched behind the blurred desktop backdrop, so card glass refracts that backdrop rather than what literally sits behind each card—using the GPU when live refraction already holds a device, or a low-res CPU pass otherwise so every card arrives on the very first frame. The backdrop image is preloaded ahead of time to avoid first-frame delay.

Each thumbnail and its backing card fly out from the window's actual position on the same spring. Because DWM thumbnails have no native spring API, we approximate the spring as a sequence of cubic curves (`thumbs::track`), verified against the analytical model in tests. Windows renders each thumbnail at its final destination size and scales it during transit; resizing it later requires the same undocumented creation flag. Transitions can reverse at any moment. On exit, the desktop blur fades out last so windows never double-render.

## Virtual desktops

Windows' public API (`IVirtualDesktopManager`) only reports which desktop owns a window; richer interfaces are private and break across Windows updates. The virtual-desktop island therefore reads desktop metadata that Explorer writes to the registry (`platform/desks.rs`, running its registry watcher thread only while the island or wheel-switching is enabled) and sends Win+Ctrl+→ / ← shortcuts to switch. One wheel notch—or one complete touchpad swipe (`core/wheel.rs`)—equals one step.

## Notification-area icons

Applications register tray icons by sending messages to the window class `Shell_TrayWnd`. Nacho Smooth creates a `Shell_TrayWnd` window in front of Explorer's, intercepts each message, and forwards it verbatim to Explorer so Explorer stays completely in sync and takes over cleanly when Nacho Smooth exits. Because Microsoft doesn't document the wire format, our parser is based on [ManagedShell](https://github.com/cairoshell/ManagedShell) (Apache-2.0) and handles arbitrary byte payloads without panicking.

Apps launched before Nacho Smooth already registered their icons with Explorer. We ask them to re-register just as Explorer does after a restart by broadcasting `TaskbarCreated`: to everyone on startup, then to apps still missing an icon after 3, 12, and 40 seconds, again if Explorer's window briefly slipped ahead of ours, and whenever the tray panel opens. Each window is prompted at most eight times so broadcasts always terminate. Updates to previously unseen icons accepted by Explorer are also adopted whenever the payload contains enough data.

Some chat clients only signal unread messages by blinking their tray icon—alternating between their icon and a blank image with no notification. Two blinks within 2.5 seconds count as active blinking (`core/blink.rs`), turning the app amber on the bar and triggering the pill if flashing alerts are enabled. If the app has no visible window, clicking either the bar icon or pill forwards the click to its tray icon (re-launching such apps often spawns a duplicate instance); if nothing happens after one second, we launch the app normally. Because clicking a tray icon on a non-blinking app can just as easily open a context menu, *Open by its tray icon* is opt-in via the app's context menu.

Standard Windows popup menus stay topmost automatically, but custom windows drawn by tray apps often do not. While a tray app's custom popup window is focused, our windows on that monitor drop directly below it in z-order. Normal taskbar-visible windows never trigger this, otherwise the bar would vanish whenever an app was focused.

## Badges

Programs using `ITaskbarList3` look up the `TaskbandHWND` window property on the taskbar and send badge/progress messages there (normally Explorer's task band). Our `Shell_TrayWnd` points `TaskbandHWND` to a small helper window of our own (`NachoSmoothTasks`) that inspects badges and progress updates and forwards everything to Explorer. We also update `TaskbandHWND` on Explorer's taskbar since some Windows builds keep it ahead of ours, saving the original handle alongside it so shutdown and `taskbar::restore` put it back cleanly; if no saved handle is found, nothing is touched. Programs that cached `TaskbandHWND` before Nacho Smooth started keep talking directly to Explorer until restarted. Progress indicators (like Explorer file copies) arrive through the exact same channel.

Store app badge counts aren't sent to a window at all—they live in Windows' notification database and are watched the same way by `badges.rs`.

## Search

`core/search.rs` scores every candidate against the query: exact match, prefix, word start, initials, subsequence with gaps, and finally a single typo. Diacritics are ignored in every language. Session/power commands and open window titles require exact matching. `core/habits.rs` boosts entries previously chosen for the same query.

Windows settings pages and system tools live in a compact static table in `shell/search.rs` with localized aliases per language. Windows maintains a larger internal list, but loading it took 17 seconds on cold start and dragged in settings missing on the host PC. Local file search queries the Windows Search index—or Everything while it is running via window messages (`platform/files/everything.rs`). We never launch Everything ourselves, and fall back to the Windows index if it doesn't reply.

Desktop shortcuts are indexed as apps whenever they launch an executable not already in the Start menu. Internal developer/build directories like `node_modules` are excluded.

## What Windows knows about apps

- Pinned apps from the Windows Start menu are imported once on user request via `Export-StartLayout`. Folders aren't exported by Windows—only the apps inside them. Windows' internal Start database is encrypted and left untouched.
- Start menu folders come straight from the shortcut directory tree (`apps::sort_into_folders`).
- Jump lists live in per-AppID binary files (`platform/jumps.rs`) whose format Microsoft doesn't document. We parse them lazily when a context menu opens and stop reading at the first non-shortcut entry. Many apps delegate recent files to Windows instead; those are queried through the documented `IApplicationDocumentLists` interface, filtering out missing files and network paths not on local disks.

## Limits and faces

AI plan limits are read passively from local files unless active querying is opted in (see below). `core/usage.rs` normalizes all sources into a unified account list: cache files T3 Code updates in `~/.t3/caches` (reading only limits and ignoring the rest), Codex session logs, Claude Code status-line output, usage percentage history from the Claude desktop app (borrowing reset times from another source when available), Orca readings in `%APPDATA%\orca` (disabled by default; keeps only the latest account per service), and custom JSON files or URLs. Directories containing local files are watched so updates appear immediately. Duplicate accounts across sources merge into one, keeping the freshest numbers. Any T3 Code account left unrefreshed more than a day behind the others is treated as stale and hidden. When T3 Code's `desktop-settings.json` indicates WSL mode, `wsl.exe` reads the same cache files inside WSL—at most once every five minutes and only while that distro is already running so we never boot WSL unexpectedly. Numbers, bars, and rings display remaining quota unless configured to show usage.

Users with multiple Claude accounts isolate them via `CLAUDE_CONFIG_DIR`, and each account's status line writes its own file named after that directory. Because idle sessions keep repeating their last-seen limits, a reading only updates state if it differs from what that same session reported before.

Provider logos (`views/marks.rs`) are traced from public-domain (CC0) Simple Icons as compact point lists and rendered in the foreground text colour. Providers without a logo fall back to their initial letter, and installed apps display their own icon inside the panel.

Claude Code and Codex can optionally be polled for live usage (`shell/ask.rs`, two separate opt-in toggles, both off by default). Codex is queried through its editor server (`codex app-server`); Claude Code is queried with `/usage` and `--safe-mode` so user hooks and plugins don't run—and if a response ever indicates it incurred cost, querying pauses until Nacho Smooth restarts. Both run only while limits are visible: at most every 10 minutes with the panel open, every 30 minutes when only on the bar, and skipped whenever a local file already has newer data. `platform/ask.rs` launches them windowless with a 30-second timeout inside a Windows Job Object so every child process terminates cleanly. Nacho Smooth never touches their credentials or endpoints; services without a clean local query command—or whose terms disallow third-party invocation—are excluded.

T3 Code agent status comes from `userdata/statev2.sqlite`, opened read-only for a single query (3 ms on a 1.2 GB database) only after its WAL changes—never held open, because T3 Code replaces the file during compaction. Only thread titles and states are queried, never message bodies. `core/agents.rs` interprets states using T3 Code's own rules, ignoring unrecognized schemas cleanly. Databases inside WSL are skipped because Windows SQLite cannot safely coordinate locks across the WSL boundary.

GitHub Copilot sessions are read from `~/.copilot/session-state` (or `COPILOT_HOME`), where each session appends to an event log. `core/copilot.rs` tracks state from event types and counts while skipping message text: a turn finishing without tool calls marks the session done, while an unanswered question or permission prompt marks it waiting. Since logs can grow to hundreds of megabytes, the initial read starts at the tail and subsequent reads only scan appended bytes. Files modified within the last two days are checked every 2 seconds, and new session folders every 15 seconds. Because crashes leave no closing event, a session stays active only while the PID in its `inuse.<number>.lock` file is alive; walking that process's ancestry also finds the app or terminal window to focus on click. Nothing runs while this feature is off.

OpenCode stores sessions in `~/.local/share/opencode/opencode.db`, queried read-only like T3 Code. From version 2 onward, sessions record their own status explicitly; older databases fall back to the last message, timing out silent runs after a while. Because OpenCode keeps permission prompts only in memory, we don't suppress its own notifications. OpenChamber delegates execution to OpenCode, so its sessions appear automatically.

Windows exposes notification text to third-party apps but strips sender images. Those live in the raw XML stored inside `wpndatabase.db`. We read everything directly from that database using Windows' built-in SQLite in read-only mode, only when the database or its WAL changes in size or timestamp (`core/looks.rs`). A directory watcher catches writes immediately, leaving only a once-per-minute sweep for expiring entries. Querying the WinRT notification API forces Windows to rewrite the entire database—280 MB per call with 30 notifications—which immediately triggers directory-change listeners; we only fall back to the WinRT API if direct SQLite reads fail, at most once a minute and never again until an external change updates the file, showing app icons in place of sender avatars when that happens.

Notification payloads can also specify click targets. Safe general URLs are opened directly; opaque app-internal arguments aren't guessed at, bringing the app window forward instead. Clicking a notification never minimizes an already-focused window the way clicking a taskbar button can.

New notifications appear either in the pill or as a corner toast card (sitting below any open panel; login codes always stay in the pill). Screen-sharing privacy is checked on demand only when a notification arrives (`platform/privacy.rs`): Windows reports presentations, cloned displays, and apps capturing via Windows APIs, though direct GPU capture goes undetected.

All Windows notification banners share a single OS window. To hide them, we shift that window off-screen below the monitors whenever it appears (`platform/wins.rs`). Windows repositions it on the next toast automatically, so there is nothing to undo regardless of how Nacho Smooth exits. Interactive banners requiring user input—and banners not matching any incoming notification—are left visible.

## Calendars

Internally, `Date` is always Gregorian across storage, user input, and date arithmetic. Alternate calendars are purely a display layer chosen under *Settings → General*—either as small secondary day labels underneath the Gregorian month grid or as the primary month-and-day layout. None of this relies on hand-rolled tables: Windows ships ICU (`platform/calendars.rs`), loaded lazily on first use to format each day's number, month, year, and locale-appropriate layout. Month boundaries derive directly from day numbers (`calendars::month`), so a few shared lines lay out every calendar system. East Asian lunar calendars render in their native script even when the UI uses another language, matching Windows' own taskbar. Only the Vietnamese lunar calendar is missing from Windows ICU and is computed astronomically from sun and moon positions (`core/calendars.rs`).

Weeks start on the Windows regional first day of the week unless overridden in settings.

## Timers and events

A stopwatch is simply a count-up timer, and a post-focus break is a standard timer—so both share one implementation. Every state transition is persisted immediately so active timers survive updates and restarts. Completion plays Windows' built-in alarm sound once. Event reminders tick on the minute clock as well, and a reminder missed during sleep still fires as long as the event hasn't started yet. Join buttons only appear when an event contains an `https` URL belonging to a recognized video-conferencing service (`core/ics.rs`), since subscribed calendars may come from untrusted sources.

## Meters

A single worker thread collects system telemetry, and only while a meter island or its detail panel is visible: every 2 seconds for the bar, every 1 second for an open panel, and every 5 seconds alongside a game. When hidden, it keeps zero handles open.

CPU load matches Windows Task Manager on the running OS version: since Windows 11 24H2, that is active utilization time; on earlier builds, it is `% Processor Utility` relative to base clock (which can exceed 100% under boost).

Windows tracks per-process runtime for every engine on every GPU regardless of vendor (`GPU Engine`). `platform/counters.rs` queries these performance counters directly rather than through PDH—PDH yields the same numbers but costs a third of a second and 6 MB just to initialize, while direct reads take under a millisecond either way. `core/gpu.rs` sums usage per engine and reports the busiest engine for the card. On multi-GPU systems, the busiest card is displayed with hysteresis so it doesn't flicker between cards unless the user pinned a specific GPU by name. Temperature is read via `D3DKMT_ADAPTER_PERFDATA` where supported, and only for the currently displayed card—querying a sleeping discrete laptop GPU would wake it up. Even a manually selected secondary GPU omits temperature while idle.

Network traffic tracks a single adapter—either the active internet route or the user's chosen adapter—preventing VPN traffic from being double-counted across virtual and physical adapters. Chosen adapters and drives are remembered while temporarily disconnected: the disk island falls back to the first available drive in the meantime, whereas the network island shows nothing rather than misleading numbers from another interface.

Per-app process breakdowns come from a single system-wide process snapshot that includes processes normal apps cannot open (such as antivirus services). `core/stats.rs` rolls each process up to its owning app by walking parent chains—treating a process as an app root if it owns a window or was launched by Explorer, a service, or Nacho Smooth—while checking creation timestamps so reused PIDs never falsely adopt unrelated parents.

Clicking a process in a detail panel offers to terminate it after confirmation. Because the snapshot may be slightly stale by then, termination checks that the PID still belongs to the same start time and refuses to kill critical OS processes, Explorer, Nacho Smooth itself, or windowless Windows components.

## Uninstalling

Windows keeps installed apps and uninstall registry entries in separate worlds with nothing linking them. `core/removal.rs` matches them by version-stripped name, entry icon executable, and install folder—ignoring shared folders containing multiple entries and refusing ambiguous ties. In those cases, and for apps without an uninstaller entry, the menu opens Windows' *Installed apps* page instead.

Store packages are removed directly via Windows APIs, Steam games via Steam, and Win32 apps via their registered uninstaller. Because many uninstallers run silently without asking, Nacho Smooth prompts first using the registry entry's display name (for example, "Git" rather than the clicked "Git Bash"). Since uninstallers routinely copy themselves to a temp folder and exit immediately, process exit proves nothing: an app is treated as removed—and its pins cleared—only once its registry entry disappears.

## Updating

`shell/update.rs` drives updates and `core/release.rs` parses GitHub's release feed. Updates are distributed through GitHub Releases (`https://github.com/nachomao/nacho-smooth/releases`, configured in `core/release.rs` as `REPO = Some("nachomao/nacho-smooth")`). Nacho Smooth checks in-app 40 seconds after startup and every six hours thereafter, alerting once per new version and never installing without explicit confirmation.

A release is accepted only if it comes from `nachomao/nacho-smooth` (upstream `fursonek/smooth` payloads are rejected), is neither a draft nor a pre-release, has a higher version number, and provides `nacho-smooth.exe` in this repository along with a SHA-256 digest. ARM64 builds look for `nacho-smooth-arm64.exe` instead so architectures never cross-update. The SHA-256 digest comes from GitHub's asset metadata and must match before anything is executed; this protects against corrupted downloads, though not against a compromised release publisher (which would require code signing).

Windows forbids overwriting a running executable, but allows renaming it. The swap works in four steps:

1. Download the release next to the running binary as `nacho-smooth.new.exe`, and verify that running `--version` prints `Nacho Smooth x.y.z` matching the announced version. Wrong-architecture binaries or files quarantined by antivirus fail cleanly here before anything changes.
2. Rename the current binary to `nacho-smooth.old.exe`, and rename `nacho-smooth.new.exe` to `nacho-smooth.exe`.
3. Launch `nacho-smooth.old.exe --handover`, which waits for the running copy to exit, starts the new binary, and monitors it for 20 seconds. If the new binary crashes or fails to open windows in time, `--handover` swaps the filenames back, relaunches the old version, and reports what happened.
4. Once the new version settles, it deletes `nacho-smooth.old.exe`.

Two contracts must therefore never break, because older versions depend on them during upgrades: the release asset filename and the output format of `--version`.

## Files

Stored under `%LOCALAPPDATA%\Nacho Smooth` (or the directory set in `NACHO_SMOOTH_HOME`; on first run without `NACHO_SMOOTH_HOME`, if `%LOCALAPPDATA%\Nacho Smooth` doesn't exist yet and legacy `%LOCALAPPDATA%\Smooth` does, user config and data are copied over while leaving the legacy folder untouched):

| | |
|---|---|
| `config.toml` | User settings; auto-reloaded on external edits; invalid fields fall back individually, and unparseable files are preserved as `config.broken.toml` |
| `todos.json`, `events.json`, `stash.json`, `screen.json` | User data (`stash.json` is DPAPI-encrypted) |
| `habits.json` | Search choice history: last 400 selections across apps, tools, and settings pages |
| `stash` | Saved clipboard images |
| `taskbar.txt` | Present only while the Windows taskbar is hidden |
| `timer.json` | Present only across an update handover to preserve a running timer |
| `update.json` | Last version run and last version notified |
| `claude.json`, `claude-….json` | Latest plan limits reported by Claude Code, one file per account |
| `crash.txt` | Most recent panic log, if any; never uploaded anywhere |

Every file is written to a sibling temp file and atomically swapped into place, so a power loss always leaves either the previous or the new version intact.

## Trying things

- `nacho-smooth --try` runs beside the Windows taskbar without hooking any keys.
- `nacho-smooth --render <view> out.png [light] [pl|ru] [scale=1.5] [scroll=300] [set=status.seconds=true] [wall=picture.jpg]` renders any view offline with mock data and no window: `bar`, `home`, `month`, `calendar`, `notes`, `notes-many`, `note`, `start`, `start-insert`, `start-new-folder`, `start-folders`, `start-folder`, `start-rename`, `search`, `clips`, `clips-pictures`, `clips-large`, `shot`, `quick`, `wifi`, `sound`, `weather`, `switcher`, `settings-look`, `widget-ai`, `pill-timer`, `pill-weather`, `pill-music-lyrics`, `lyrics`, `bar-quiet`, `update`, `updating`…
- `nacho-smooth --render layers <folder> <view>…` exports separated layers—content without glass, standalone icons, and `layers.json` with exact layout coordinates. Views accept inline parameters such as `pill-volume:0.4` or `search:timer 10`. Screenshots and the promo film are composited from these outputs.
- `NACHO_SMOOTH_HOME` overrides the data folder, allowing two independent instances to run side by side.
- `NACHO_SMOOTH_SCREEN=1` restricts rendering to that zero-indexed monitor (`1,2` selects both). `NACHO_SMOOTH_TEST=1` enables automated test mode without stealing focus or touching the clipboard.
- `cargo run -p nacho-smooth-platform --example probe -- <part>` dumps raw platform-layer diagnostics.

## Left out on purpose

- A built-in chat assistant: not before 1.0. It would require API keys, a rich response renderer, and a strong justification for living inside a desktop shell.
- Silent self-installing updates: a shell shouldn't restart itself in the middle of your work.
- Replacing Win+Tab and virtual desktops outright: Windows exposes no public API for them, so the island drives Windows' own shortcuts.
