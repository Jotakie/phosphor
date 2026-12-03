# Contributing

Thanks for wanting to help! This project has one rule that trumps everything else: **it has to stay light.** A wallpaper is something you never stop running, so every tenth of a percent of CPU matters.

## Getting set up

```powershell
cargo build --release
.\target\release\phosphor.exe
```

You'll need Windows 10 or 11 and a stable Rust toolchain. Format with `cargo fmt` (the max line width is 120).

## Before you open a PR

1. **Measure.** Run `cargo run --release --example bench` before and after your change, and paste both outputs into the PR.
2. **Look at it.** `cargo run --release --example probe -- builtin:synthwave Retrowave 3 out.png` renders a frame without touching your desktop. Attach a picture if you changed anything visual.
3. **Try the stop paths.** Quit from the tray, press Stop in the app, and kill the engine in Task Manager. Your own wallpaper should come back every time.

## Good first contributions

- **A new look.** Add an entry to `LOOKS` in `src/presets.rs`: it's just a function that sets fields on a `Profile`.
- **A new built-in scene.** Add a file in `src/media/scenes/` that implements `Source`, and register it in `scenes::open`. Keep it small: 128–256 px wide is plenty, because the grid samples it. If it reacts to the mouse, implement `set_pointer` and `uses_pointer`. Simple procedural ones can also go in `src/media/generators.rs`.
- **A new character set.** Add it to `CHARSETS`, ordered from darkest to brightest.

## Where things live

| You want to change… | Look in |
|---|---|
| How a frame becomes characters | `src/pipeline.rs` |
| How characters are drawn on screen | `src/gpu.rs` (shader) and `src/canvas.rs` (CPU fallback and preview) |
| The tray, auto-pause or desktop layer | `src/bin/engine.rs` |
| The settings window | `src/gui/` |
| Video decoding | `src/media/video.rs` |

## Making a release

Always build releases with `.\scripts\release.ps1`, not a plain `cargo build --release`. The script remaps the source paths Rust would otherwise bake into the programs (they contain your user name), checks that none are left, and writes `dist\phosphor-<version>-windows-x64.zip`.

## Regenerating the README images

All the pictures in `docs/images` are rendered by the engine itself, so anyone can rebuild them:

```powershell
cargo run --release --example gif -- builtin:synthwave Retrowave docs/images/hero.gif w=960 h=540 font=8 secs=5
cargo run --release --example gif -- builtin:void Matrix docs/images/gallery/matrix.gif w=640 h=360 font=8 secs=3 warmup=4 colors=64
cargo run --release --example gif -- builtin:synthwave Ghost docs/images/looks/ghost.png w=640 h=360 font=7 secs=0.2
cargo run --release --example gif -- builtin:eye Luminous docs/images/scenes/crimson-eye.gif w=640 h=360 font=8 secs=7.7 fps=12 colors=96 warmup=3 mouse=path cursor=1
```

`mouse=path` moves a pretend cursor around for the interactive scenes, and `cursor=1` draws it.

For app screenshots, `phosphor.exe --screenshot out.png effects` renders the window offscreen and saves it. Set `PHOSPHOR_SETTINGS_DIR` to a scratch folder so your own profiles stay out of the picture.
