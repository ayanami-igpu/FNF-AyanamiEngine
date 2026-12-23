# FNF Ayanami Engine (

A Rust rewrite of the Ayanami Engine (a Psych Engine fork) that runs on **Windows, Linux, macOS, Android and iOS** from a single code base. It is a native port of the core gameplay: no Haxe, Lua or HScript runtime is involved.

<p align="center">
  <img src="docs/img/bopeebo.png" width="49%" alt="Bopeebo">
  <img src="docs/img/dad-battle.png" width="49%" alt="Dad Battle">
</p>
<p align="center">
  <img src="docs/img/menu.png" width="49%" alt="Freeplay menu">
  <img src="docs/img/phone-landscape.png" width="49%" alt="Wide phone screen">
</p>

## Features

- Freeplay menu, countdown, notes and sustains, health, score, ratings, combo pop-ups, note splashes, camera zoom, character icons, pause, game over and results.
- Psych Engine hit windows (45 / 90 / 135 ms), ghost tapping, botplay, practice mode, downscroll and middlescroll, scroll speed.
- Reads the original chart, character, stage and week JSON files and Sparrow atlases from `assets/` unchanged, including legacy charts.
- Touch controls: four screen columns are the four lanes, with multi-touch and sliding between lanes.
- wgpu renderer (Vulkan, Metal, DX12) in a virtual 1280x720 space with letterboxing, so any screen shape works.

Not included: Lua/HScript modding, chart and character editors, video cutscenes, Discord RPC, achievements and the mods menu. Only the week 1 stage has its background layers; other stages use a flat background with the characters placed from the stage JSON.

## Assets

Game assets are not stored in this repository. Extract every `ayanami-assets-*.zip` into `assets/` (desktop) or `/storage/emulated/0/Ayanami/` (Android), and build Android with `--no-assets`.

## Run on desktop

Requires a recent stable Rust toolchain. On Linux install `libasound2-dev` and the X11/Wayland development packages first.

```sh
cargo run --release
```

The game looks for `./assets` (or the `AYANAMI_ASSETS` environment variable).

| Input | Action |
|---|---|
| `A S W D` / arrow keys | Lanes |
| `Enter` / `Space` | Accept |
| `Esc` | Pause / back |
| Touch screen | Lanes and menus |

Settings are stored in `~/.config/ayanami-rs/settings.json` (`%APPDATA%` on Windows).

## Android

Needs the Android SDK and NDK, [`cargo-ndk`](https://github.com/bbqsrc/cargo-ndk) and Gradle.

```sh
tools/build-android.sh assets            # debug APK
tools/build-android.sh assets --release  # release APK
```

`tools/prepare-assets.sh` bundles a smaller copy of the assets (no `.mp3` duplicates, no videos: 543 MB down to about 288 MB). That is still more than Google Play allows in a base APK, so a Play Store release needs asset packs.

### Small APK with imported assets

```sh
tools/build-android.sh --no-assets --release
```

Copy the **contents** of `assets/` to `/storage/emulated/0/Ayanami/`, then grant storage access on first launch and reopen the game.

## HUD layout

Edit `config/layout.json` in the asset folder (1280x720 coordinates). Changes apply the next time a song starts.

## iOS

See [ios/README.md](ios/README.md) for building the static library and wiring it into an Xcode project.

## Project layout

| Path | Contents |
|---|---|
| `crates/ayanami-core` | Game logic with no GPU or audio dependency: charts, conductor, judging, sustains, health, score, atlases, characters, stages, weeks. |
| `crates/ayanami-app` | Window, renderer, audio, input, screens, Android and iOS entry points. |
| `android/`, `ios/`, `tools/` | Mobile projects and helper scripts. |
| `assets/` | Game assets, used as they are. |

## Development

```sh
cargo test --workspace
```

The tests include checks against the real assets: every base game chart, character, stage and week is parsed, and a perfect run of Bopeebo must finish with no misses.

Screenshots without a display (software Vulkan such as lavapipe is enough):

```sh
cargo run --release -- --screenshot out.png --song bopeebo --difficulty Normal --at 14 --botplay
```

## Status

Verified: the unit and asset tests, and rendering through a software Vulkan driver. **Not yet verified**: audio on a real device and the Android and iOS builds, because the required toolchains were not available during development. Bug reports for those targets are welcome.

## Credits

Based on [Psych Engine](https://github.com/ShadowMario/FNF-PsychEngine) by Shadow Mario and contributors (artwork by Riveren), and on the original FNF-AyanamiEngine. Friday Night Funkin' belongs to its creators. Licensed under Apache-2.0, see [LICENSE](LICENSE) and [NOTICE](NOTICE).
