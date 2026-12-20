# ayanami-rs

A Rust port of the core gameplay of [FNF-AyanamiEngine](https://github.com/ayanami-igpu/FNF-AyanamiEngine)
(a Psych Engine fork) with desktop, Android and iOS targets.

Game assets are **not** included. Clone the original repository and point the
game at its `assets` folder.

## Layout

| Crate | Purpose |
|---|---|
| `crates/ayanami-core` | Platform-independent game logic: charts, conductor, hit judging, sustains, health, score, Sparrow atlases, characters, stages, weeks. Fully unit-tested, no GPU or audio. |
| `crates/ayanami-app` | winit window, wgpu renderer, kira audio, touch/keyboard input, menu, gameplay and results screens, Android/iOS entry points. |

## Run on desktop

```sh
git clone https://github.com/ayanami-igpu/FNF-AyanamiEngine
AYANAMI_ASSETS=FNF-AyanamiEngine/assets cargo run --release
```

Keys: `A S W D` or arrow keys for the lanes, `Enter`/`Space` accept, `Esc` pause/back.
Touch screens work too (four screen columns are the four lanes, multi-touch and sliding between lanes).
Settings are saved to `~/.config/ayanami-rs/settings.json`.

### Screenshots without a display

```sh
ayanami --screenshot out.png --song bopeebo --difficulty Normal --at 14 --botplay
```

## Mobile

* **Android**: `tools/build-android.sh <assets folder> [--release]` (needs Android SDK/NDK, `cargo-ndk`, Gradle). Assets are bundled into the APK; `tools/prepare-assets.sh` drops `.mp3` duplicates and videos (543 MB -> about 288 MB). That is still above Google Play's base APK limit, so a Play release needs asset packs.
* **iOS**: see `ios/README.md`.

## Scope

Ported: freeplay menu, countdown, notes and sustains, hit windows, ghost tapping, botplay, practice mode, downscroll/middlescroll, health, score and ratings, combo pop-ups, splashes, camera, icons, characters, pause, game over and results.

Not ported: Lua/HScript modding, chart and character editors, video cutscenes, Discord RPC, achievements, mod menu. Only the week 1 stage has its background layers; other stages show a flat background with the characters placed from the stage JSON.

## Verification status

* `cargo test --workspace`: 84 tests pass (including tests against the real assets).
* Rendering was checked headlessly with a software Vulkan driver (screenshots).
* **Not verified**: audio playback on a real device, the Android build and the iOS build (the required toolchains were not available).

## License

Apache-2.0, like the original. See `LICENSE` and `NOTICE`.
