# G-Islet

A free, open-source Dynamic Island **and Dock** for Windows 10 and 11, written in Rust.

A small island sits at the top centre of your screen. Closed, it shows the time or your network
speed, a pair of eyes that follow the mouse (music bars while a song plays), a running timer, a
message you set, or what your AI coding agent is doing. Hover it (or click, or press
**Ctrl+Alt+Space**) and it opens into a panel. At the bottom of the screen a Dock holds your
pinned and running apps, a Start button, and a small tray.

## Screenshots

The whole screen: the notch at the top, desktop widgets on the right and the Dock at the bottom
(shown on a plain background instead of a wallpaper):

![G-Islet on a whole screen: notch, desktop widgets and Dock](docs/screenshots/screen.png)

The closed notch in the default **pill** style (net speed, day and time, eyes that follow the mouse):

![The closed G-Islet notch, a floating pill](docs/screenshots/notch.png)

The Dock: Start button, pinned and running apps, Google AI search, tray apps, volume, net speed,
CPU and RAM, weather and the clock:

![The G-Islet Dock](docs/screenshots/dock.png)

<table>
<tr>
<td width="72%"><img src="docs/screenshots/settings.png" alt="G-Islet Settings, Look tab"><br>Settings: a tab for every area, each option on its own card.</td>
<td width="28%"><img src="docs/screenshots/widgets.png" alt="G-Islet desktop widgets: clock, calendar, system, drives"><br>Desktop widgets: clock, calendar, system, drives.</td>
</tr>
</table>

## The island

| Page | What it does |
| --- | --- |
| Home | Music, timer, weather, holidays and your last copy on one screen |
| Music | Now playing for any app that uses Windows media controls, with a seek bar and synced lyrics. **My music** plays MP3/FLAC/OGG/WAV files from your PC; **Radio** searches free internet radio stations and keeps favourites |
| Calendar | Month view, events from an `.ics` link (Google, Outlook, iCloud "secret address"), and public holidays for your country |
| Timers | Pomodoro focus with automatic breaks, countdown, stopwatch, water reminder. A running timer keeps counting if you restart |
| Clipboard | Searchable history of text you copy, with pins, and recent copied images. Copies that password managers mark private are skipped; the history is encrypted for your Windows user, images are never saved to disk |
| Notes | Quick notes that save as you type |
| Tasks | A to-do list with reminders (in 15 min, in an hour, or at a time). Due reminders pop up on the notch |
| AI usage | Claude Code tokens for the current 5-hour block (and when it resets), today and the last 7 days; Codex plan limits used. Read from the agents' own logs on your PC |
| Shelf | Drop files on the island to park them; drag them back out, open them or show them in their folder. New downloads can land here automatically |
| System | CPU, memory, disk, network, battery, a volume slider, and which apps are using the microphone or camera |
| Weather | Now, the next five days and air quality for any city |
| Tools | World clock, calculator and unit converter, island message, teleprompter, screenshots (whole screen or a part you drag out, with a 3/5/10 s timer; copied and/or saved to Pictures\Screenshots), screen recording (Windows Snipping Tool), prayer times. Each tool can be hidden |
| Screen time | How long you used each app today, counted only while you are at the PC |

On the closed island: scroll to change the volume (with an on-screen bar), and see a dot while the
microphone or camera is in use. Alerts: downloads in progress (size and speed) and finished, charger plugged in, battery low (you
choose the level), upcoming events, prayer times, task reminders. New alerts make the notch glow for a moment.

The notch opens and closes with a smooth morph and pages slide when you switch them. Right-click it
for Settings, bringing back the Windows taskbar, or quitting G-Islet. Settings > Notch > Style picks
its shape: **square** or **round** (hanging from the screen edge), **bubble** or **pill** (floating just
below it, the default), or a **bar across the top** (app in front, network speed, what's playing, clock,
battery, volume) that keeps windows from covering it. The closed notch can show a battery ring (CPU on a
desktop) on the left. Settings > General chooses **Notch and Dock, Notch only or Dock only**.

## Desktop widgets

Cards that sit on the desktop under your windows: Clock, Weather, Calendar, Reminders, Tasks,
Notes, Drives and System (CPU, RAM, GPU and network). Turn them on in Settings > Widgets and drag
each by its title to where you want it.

## Keyboard shortcuts

| Keys | Does |
| --- | --- |
| Ctrl+Alt+Space | Open or close the notch |
| Win+G | Ask Google AI from the Dock (only if the Xbox Game Bar doesn't hold Win+G) |
| Ctrl+Alt+Shift+S | Screenshot of part of the screen |
| Ctrl+Alt+Shift+F | Screenshot of the whole screen |
| Ctrl+Alt+Shift+O | Settings |
| Ctrl+Alt+Shift+D | Show or hide the Dock |
| Ctrl+Alt+Shift+P | Play or pause music |
| Ctrl+Alt+Shift+V | Clipboard history |
| Ctrl+Alt+Shift+N | Notes |
| Ctrl+Alt+Shift+T | Start or pause the timer |

Each one can be turned off in Settings > Shortcuts, which also tells you if another app already
took the keys. Letter shortcuts use Shift as well because Ctrl+Alt is AltGr on many keyboards.

## The Dock

Pinned apps (drop an app, shortcut or file on the Dock to pin it), running apps with a dot, click to
open, switch to or minimise, right-click for open new / pin / unpin / close. Right-click Start for
Terminal, Task Manager, Settings, Run, Lock, Sleep, Sign out, Restart and Shut down. Icons grow under the
mouse if you like (only the one under the mouse). Right-click an empty part of the Dock to pin an app,
open Settings or quit. Tray items: a search box that asks **Google AI Mode** (or opens Gemini with
your question copied), AI agent usage, a download in progress, a ^ arrow listing the apps in the
Windows system tray (click to open; right-click to pin, open its file location or end the task), volume (scroll it; click for a
sound mixer with the output device, master volume and a slider per app), network, CPU and memory, weather with air
quality, the clock (opens Windows notifications), show desktop. The Dock can hide until you move the
mouse to the bottom edge, and can be split in three: Start bottom-left, apps in the middle, tray
bottom-right, each with or without rounded corners.

**Hide the Windows taskbar** is off by default. When you turn it on, G-Islet remembers how your
taskbar was set up and puts it back when you turn the option off or quit G-Islet (and on the next
start if G-Islet ever crashed).

## Look

Dark, light, **cream** (orange and black), **dark cream** (espresso, cream and orange) and **glass** (see-through with the desktop blurred behind) themes, any accent colour, and a **square / round /
pill** shape with a slider for how round the corners are. Settings > General sets the transparency
of the notch and Dock, the font (Windows fonts or any .ttf/.otf file) and the size (75-200%, on top
of the Windows display scale, so it stays sharp on 4K). Every feature above has its own switch in
Settings, as do the pages, the Dock and each tray item.

No account, no ads, no tracking. Everything is stored in `%APPDATA%\G-Islet`.

## Install

Download `g-islet.exe` and `install.ps1` from the [latest release](https://github.com/DakaGoa/G-Islet/releases/latest)
into one folder (or build it yourself, below), then run:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

It installs for your user only (no admin rights) to `%LOCALAPPDATA%\Programs\G-Islet`, adds a Start
menu shortcut and an entry in **Settings > Apps**, and starts G-Islet. To remove G-Islet use
Settings > Apps, or `uninstall.ps1` (add `-RemoveData` to delete your settings too).

**Updates are automatic.** A minute after start and then every 6 hours G-Islet asks GitHub for the latest
release. If it is newer, G-Islet downloads `g-islet.exe`, checks it against the SHA-256 checksum GitHub
publishes for it (and installs nothing if it doesn't match), puts it in place and restarts by itself once
the notch is closed. Settings > About shows the version, has **Check for updates**, and can turn
automatic updates off.

Maintainers publish a release by bumping `version` in `Cargo.toml` and pushing a matching tag
(`git tag v0.2.0 && git push --tags`); `.github/workflows/release.yml` builds and attaches the files.

## Build

```powershell
cargo build --release
cargo test
```

The app is `target\release\g-islet.exe`. Turn on **Start with Windows** in Settings.

## AI agents on the island

Make your agent's hooks run `g-islet.exe --agent <state> "<name>"`, where state is `busy`, `ask`,
`done` or `clear`. For Claude Code, add hooks in `~/.claude/settings.json` that run, for example,
`g-islet.exe --agent busy "Claude Code"` on `UserPromptSubmit`, `ask` on `Notification` and
`done` on `Stop`.

## What goes online

Only these optional things, and only what they need. Each can be turned off.

- **Weather and air quality**: your city name (to find it) and its coordinates go to [Open-Meteo](https://open-meteo.com/).
- **Lyrics**: the song title and artist go to [LRCLIB](https://lrclib.net/).
- **Holidays**: your country code goes to [Nager.Date](https://date.nager.at/).
- **Calendar**: the `.ics` link you enter is fetched directly.
- **Radio**: your search words go to [Radio Browser](https://www.radio-browser.info/); the station you pick streams from its own server.
- **Dock search**: opens your browser at Google (AI Mode) with your question, or at Gemini. G-Islet itself sends nothing.
- **Updates**: asks GitHub's API for the latest G-Islet release and downloads it (nothing about you is sent).

Prayer times, world clock, calculator and screen time are worked out on your PC.

## Where the ideas come from

G-Islet is a clean-room app inspired by the free features of Intip, Vayli and Smart Notch and by the
Dynamic Island and Dock in WacOS. No code, assets, icons or text from any of them were used. See
[`replica/recon.md`](replica/recon.md) for the feature research and
[`replica/features.csv`](replica/features.csv) for what is in and what is out.

## Not included

- App notifications: Windows only lets packaged (MSIX) apps read them.
- Sending files to your phone: needs a phone app and a pairing service.
- Currency conversion and paid "Pro" features.
- AAC/M4A playback (patent-encumbered codec) and station song titles on radio.
- Calendar events that repeat show only their first date.

## License

MIT. Third-party crates and services are listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
