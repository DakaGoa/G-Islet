# Recon: Intip + Vayli + Smart Notch + WacOS island → G-Islet

Clean-room recon. Sources are public store listings and product sites only. No binaries,
bundles, network traffic or source code of any of the four products were read or copied.
WacOS is source-available under a licence that forbids reusing its code, algorithms, shaders or
assets in another project (LICENSE §2a), so only its public README feature list was used, the
same way the store listings were.

## 1. Scope

- **Platform:** Windows 10 (19041+) / 11 desktop.
- **Slice:** the "notch" core loop: a small island at the top of the screen that opens on hover
  and puts the everyday tools one move away (now playing, timers, clipboard, notes, files, stats).
- **For:** the user, published as a free MIT-licensed app. Only features that need no paid
  licence, account, API key or proprietary service go in.

## 2. Sources

| source | url | gives |
| --- | --- | --- |
| Intip store listing | https://apps.microsoft.com/detail/9pft2cqz038n | full feature list, changelog, free vs Plus/Pro |
| Vayli features page | https://vayli.in/features/ | 18 tools with descriptions |
| Vayli store listing | https://apps.microsoft.com/detail/9pj5b1hxnskv | pitch, hover/shortcut open |
| Smart Notch store listing | https://apps.microsoft.com/detail/9n1d46f5x565 | free vs Pro list, changelog |
| SmartNotch (macOS) site | https://smartnotch.online/ | same idea on macOS (different product) |
| WacOS README | ../WacOS-main/README.md (Features, "Dynamic Island") | island: music, timers, notifications, volume, clipboard (20 items) |

Pricing signal: Vayli is paid after a 3-day trial; Intip is free with Plus/Pro; Smart Notch is
free with a one-time Pro. What all three give away free is the core loop below.

## 3. Screen inventory

| ID | screen | how you get there | purpose | key components | states |
| --- | --- | --- | --- | --- | --- |
| S01 | Closed island | always on, top centre | glanceable live activity | pill, clock, mini art, timer text, agent dot | idle, music playing, timer running, banner, agent busy/done |
| S02 | Open panel: Home | hover the island | the day at a glance | tab bar, tiles (music, timer, stats, last clip) | empty (nothing playing) |
| S03 | Media | tab | now playing + controls + lyric line | art, title/artist, ⏮ ⏯ ⏭, progress, lyric | no session, paused, no lyrics |
| S04 | Timers | tab | pomodoro, countdown, stopwatch, water | mode chips, big time, start/pause/reset | idle, running, break, finished |
| S05 | Clipboard | tab | searchable history, pin | search box, list rows, pin, copy, delete | empty, filtered-empty |
| S06 | Notes | tab | quick notes, autosave | list, editor | empty |
| S07 | Shelf | tab / drop files on island | park files | drop zone, file rows, open, reveal, remove | empty, drag hover |
| S08 | System | tab | CPU, RAM, disk, battery, net speed | bars, numbers | no battery |
| S09 | Weather | tab | now + next days for a city | temp, condition, list | no city set, offline |
| S10 | Message | tab | banner text on the island | text box, colour, show/clear | off, showing |
| S11 | Settings | tab | theme, accent, tabs on/off, start with Windows, city | toggles, colour picker | — |

## 4. Flows

```
F01 Glance: user looks up -> S01 shows song / timer / clock            0 clicks
F02 Control music: hover S01 -> S02/S03 -> click ⏯                       1 click
F03 Focus session: hover -> S04 -> Pomodoro -> Start; S01 shows minutes   2 clicks
    edge: break starts automatically, session finished banner, app restart mid-session
F04 Re-paste something: hover -> S05 -> type search -> click row (copies) 2 clicks
    edge: password-manager copies are skipped, duplicate copies collapse
F05 Park a file: drag file onto S01 -> S07 lists it; later open/reveal    0 clicks + drag
F06 Away message: hover -> S10 -> type "Back in 10" -> Show               2 clicks
F07 AI agent finished: hook runs `g-islet --agent done` -> S01 shows a dot + text
```

## 5. Components

island pill (closed/open), tab bar, tile, icon button, progress bar, list row (with pin/delete),
search field, text editor, drop zone, toggle, colour swatch, banner. One dark theme, one light
theme, accent colour.

## 6. Inferred data model

```
ClipItem   text, pinned, copied_at                 evidence: Vayli/Smart Notch clipboard   high
Note       id, text, updated_at                    evidence: Vayli Notes                   high
ShelfItem  path                                    evidence: Vayli shelf, Smart Notch Pro  high
Timer      mode (focus|break|countdown|stopwatch), started_at, duration, paused_elapsed,
           sessions_done                           evidence: all three                     high
Settings   theme, accent, tabs[], start_with_windows, city{name,lat,lon}, water_every_min
                                                   evidence: settings sections             medium (guess on shape)
AgentState state (busy|ask|done), text, at         evidence: Intip/Smart Notch agent alerts high
```

All stored locally as JSON in `%APPDATA%\G-Islet`. No account.

## 7. Feature matrix

See `features.csv`.

## 8. What is not cloned, and why

- Paid tiers (Intip Plus/Pro, Smart Notch Pro, all of Vayli after trial): left out on request.
- Analytics and Revenue (Plausible, DataFast, Stripe, Gumroad): need third-party accounts/keys.
- Notifications from WhatsApp/Discord: Windows only lets packaged (MSIX) apps read them.
- Currency conversion: needs a rates feed with terms; the other units are pure maths.
- Prayer times, public holidays, phone file transfer, screen recording, taskbar-replacing dock and
  Start menu: real work each, deferred (see `could` rows).
- Their names, icons, screenshots, wording and themes: not used.

## 9. Size

11 screens, 7 flows, 6 entities. Hard parts: Windows media session (WinRT) with album art,
a borderless always-on-top window that grows on hover, clipboard watching that respects
password managers. Size **M** for the full matrix; this round ships the `must` rows plus the
cheap `should` rows.
