# Third-party notices

G-Islet's own code is MIT. It is built with these open-source crates, plus their dependencies:

- MIT and/or Apache-2.0: eframe/egui, windows (windows-rs), sysinfo, arboard, ureq, serde,
  serde_json, image, winreg, embed-resource (build only).
- rodio (MIT/Apache-2.0) with **cpal** (Apache-2.0) and **Symphonia** (MPL-2.0) for audio
  decoding. Symphonia is used unmodified; its source is at https://github.com/pdeljanov/Symphonia.

Run `cargo license` for the full list with licences.

## Services

- **Open-Meteo** weather, geocoding and air-quality data, licensed CC BY 4.0. Attribution is
  shown in the Weather page. https://open-meteo.com/
- **LRCLIB** synced lyrics, a free, open lyrics database. https://lrclib.net/
- **Nager.Date** public holidays, a free open-source API (MIT). https://date.nager.at/
- **Radio Browser** community directory of internet radio stations (free, public domain data).
  https://www.radio-browser.info/ Stations' streams belong to their owners.

## Fonts

G-Islet uses the Segoe UI, Segoe Fluent Icons / MDL2 Assets and Segoe Script fonts already
installed with Windows; it does not ship them. egui's bundled fallback fonts (Ubuntu-Light, Hack,
Noto Emoji, emoji-icon-font) keep their own open licences.
