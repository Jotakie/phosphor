<div align="center">

# ▓▒░ Phosphor

**Your desktop, but every pixel is a character.**

Phosphor is a live wallpaper engine for Windows that turns pictures, videos, GIFs and built-in animated scenes into ASCII art and draws it behind your desktop icons.<br>
It's written in Rust, it renders on the GPU, and it uses less CPU than your clock widget.<br>
<sub>It's named after the glowing coating inside old CRT screens, the stuff that made terminal text shine.</sub>

[![Latest release](https://img.shields.io/github/v/release/Jotakie/phosphor?color=39ff88&label=release)](https://github.com/Jotakie/phosphor/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Jotakie/phosphor/total?color=39ff88)](https://github.com/Jotakie/phosphor/releases)
[![Build](https://github.com/Jotakie/phosphor/actions/workflows/ci.yml/badge.svg)](https://github.com/Jotakie/phosphor/actions/workflows/ci.yml)
[![Stars](https://img.shields.io/github/stars/Jotakie/phosphor?style=flat&color=yellow)](https://github.com/Jotakie/phosphor/stargazers)
![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6?logo=windows)
[![Rust](https://img.shields.io/badge/Rust-2021-orange?logo=rust)](https://www.rust-lang.org)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

<a href="https://github.com/Jotakie/phosphor/releases/latest"><img src="https://img.shields.io/badge/Download_for_Windows-free,_no_install-39ff88?style=for-the-badge&logo=windows&logoColor=black&labelColor=39ff88" alt="Download for Windows" height="42"></a>

**[Download](https://github.com/Jotakie/phosphor/releases/latest)** · **[Website](https://jotakie.github.io/phosphor/)** · **[New scenes](#new-in-04-scenes-that-look-back)** · **[Math wallpapers](#write-your-own-wallpaper-in-math)** · **[See all 14 looks](#14-looks-one-click-each)** · **[How it works](#how-it-works)**

<img src="docs/images/hero.gif" alt="An animated synthwave sunset made entirely of ASCII characters" width="100%">

<sub>The built-in <b>Synthwave</b> scene with the <b>Retrowave</b> look. The sun is made of <code>#</code> and <code>%</code>, the grid of <code>=</code> and <code>+</code>. <a href="docs/images/synthwave-1080p.png">See a full 1080p frame →</a></sub>

<sub>If Phosphor makes your desktop a little happier, a ⭐ helps other people find it.</sub>

</div>

---

## Why I made this

I wanted my desktop to look like a terminal from a sci-fi movie, without paying for it in fan noise.

Most live wallpaper apps are built on a browser engine and quietly eat a few percent of your CPU forever. That bugged me, so this one is built the other way around: do as little as possible, and only when something on screen actually changes.

- A still picture is drawn **once**, and then the engine sleeps. It really does use 0% CPU.
- A video plays at about **1.5% of a 4-core CPU**, and most of that is Windows decoding the video, not us.
- The moment a game goes fullscreen or a maximized window covers the desktop, it **pauses itself**.
- When you quit, **your normal wallpaper comes back**, even if the app crashed or you killed it in Task Manager.

## New in 0.4: scenes that look back

Ten new built-in scenes, and some of them notice your mouse. The eye follows your cursor around the desktop, right behind your icons.

<img src="docs/images/scenes/crimson-eye.gif" alt="A huge ASCII eye with a red iris that follows the mouse cursor" width="100%">

<sub><b>Crimson Eye</b> with the <b>Luminous</b> look. It blinks, its pupil narrows when you move fast, and when you leave the mouse alone it starts looking around by itself.</sub>

<table>
  <tr>
    <td width="50%"><img src="docs/images/scenes/sakura.gif" alt="An ASCII cherry tree growing, blooming and losing its petals"><br><b>Sakura</b>: a cherry tree grows from a spark, blooms, turns to autumn and scatters. A new tree every cycle.</td>
    <td width="50%"><img src="docs/images/scenes/lock-on.gif" alt="A HUD crosshair following the cursor over flickering red blocks"><br><b>Lock On</b>: a targeting HUD that chases your cursor and locks on when you stop.</td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/scenes/clockwork.gif" alt="Meshing ASCII gears turning"><br><b>Clockwork</b>: a gear train where every tooth actually meshes.</td>
    <td width="50%"><img src="docs/images/scenes/golden-waves.gif" alt="Golden ribbons of rippling stripes"><br><b>Golden Waves</b>: brushed-gold ribbons. Your cursor leaves a ripple.</td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/scenes/dopamine.gif" alt="The word DOPAMINE in big outlined letters over a heat map"><br><b>Banner</b>: any word you type, in big letters over a glitchy heat map.</td>
    <td width="50%"><img src="docs/images/scenes/formula-galaxy.gif" alt="A spiral galaxy drawn from a math formula"><br><b>Formula</b>: this galaxy is one line of math. <a href="#write-your-own-wallpaper-in-math">Write your own →</a></td>
  </tr>
</table>

<table>
  <tr>
    <td align="center"><img src="docs/images/scenes/watcher.png" width="260"><br>Watcher</td>
    <td align="center"><img src="docs/images/scenes/nebula.png" width="260"><br>Nebula</td>
    <td align="center"><img src="docs/images/scenes/spectrum.png" width="260"><br>Spectrum</td>
  </tr>
</table>

Most of them react to the cursor: both eyes, Lock On, Golden Waves, Nebula, Banner, Sakura (the wind follows it) and your own formulas. Each profile has a **Follow mouse** switch, on the Source card or the Motion tab. Turn it off and they move on their own instead.

## Write your own wallpaper in math

Pick **Formula** and type an expression. It runs for every character on screen, every frame, and the answer is how bright that spot is. Give three values and you get red, green and blue.

<img src="docs/images/app-formula.png" alt="The settings app with the formula editor, example buttons and the Follow mouse switch" width="100%">

```
0.5 + 0.5*sin(r*10 - t*2 + sin(a*3 + t))                      twister (the default)
pow(max(0, sin(a*2 + ln(r)*4 - t)), 3) * exp(-r*1.2) * 2.5    galaxy
fbm(x*3, y*3 + t*0.2) * (0.25 + exp(-md*md*3))                a spotlight that follows the mouse
0.5 + 0.5*sin(x*3 + t), 0.5 + 0.5*sin(y*4 - t*1.3), 0.5       red, green, blue
```

| You can use | |
|---|---|
| Position | `x`, `y` (0 in the middle, `y` is ±1 at the top and bottom), `r` (distance from the middle), `a` (angle), `u`, `v` (0 to 1 across the screen) |
| Time | `t` (seconds) |
| Mouse | `mx`, `my` (where the cursor is) and `md` (distance to it) |
| Functions | `sin cos tan asin acos atan atan2 sinh cosh tanh abs sqrt exp ln log2 log10 pow floor ceil round fract sign min max mod clamp mix step smoothstep hypot noise fbm rand if` |
| Operators | `+ - * / % ^`, comparisons give 1 or 0, and `2x` means `2*x` |
| Your own names | `d = hypot(x, y); 0.5 + 0.5*sin(d*20 - t)` |

There are ten examples one click away in the app, and a typo gets a plain-English error under the editor instead of a black screen. Formulas are compiled to a small bytecode once, and if yours doesn't use `t` or the mouse, it's drawn once and then costs nothing at all.

## See it move

<table>
  <tr>
    <td width="50%"><img src="docs/images/gallery/matrix.gif" alt="Matrix digital rain"><br><b>Matrix</b>: katakana rain with bloom, over an empty canvas</td>
    <td width="50%"><img src="docs/images/gallery/amber-crt.gif" alt="Amber CRT rings"><br><b>Amber CRT</b>: scanlines, vignette and a little flicker</td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/gallery/cyberpunk.gif" alt="Cyberpunk plasma"><br><b>Cyberpunk</b>: a purple-to-cyan gradient over plasma</td>
    <td width="50%"><img src="docs/images/gallery/thermal.gif" alt="Thermal fire"><br><b>Thermal</b>: the Fire scene in block characters</td>
  </tr>
</table>

## The settings app

Everything is changed live. Move a slider and your desktop updates within half a second.

<img src="docs/images/app.png" alt="Phosphor settings window: profiles, live preview and style options" width="100%">

<table>
  <tr>
    <td width="50%"><img src="docs/images/app-effects.png" alt="Effects tab: glow, scanlines, digital rain"><br>Effects: tone, glow, scanlines, vignette, flicker, digital rain and wave</td>
    <td width="50%"><img src="docs/images/app-color.png" alt="Color tab: gradient mode"><br>Color: single color, original colors, gradient or rainbow</td>
  </tr>
</table>

## 14 looks, one click each

All of these are the same scene. A look is just a starting point; every setting stays yours to tweak.

<table>
  <tr>
    <td align="center"><img src="docs/images/looks/retrowave.png" width="260"><br>Retrowave</td>
    <td align="center"><img src="docs/images/looks/terminal.png" width="260"><br>Terminal</td>
    <td align="center"><img src="docs/images/looks/matrix.png" width="260"><br>Matrix</td>
  </tr>
  <tr>
    <td align="center"><img src="docs/images/looks/amber-crt.png" width="260"><br>Amber CRT</td>
    <td align="center"><img src="docs/images/looks/cyberpunk.png" width="260"><br>Cyberpunk</td>
    <td align="center"><img src="docs/images/looks/full-color.png" width="260"><br>Full Color</td>
  </tr>
  <tr>
    <td align="center"><img src="docs/images/looks/mosaic.png" width="260"><br>Mosaic</td>
    <td align="center"><img src="docs/images/looks/rainbow.png" width="260"><br>Rainbow</td>
    <td align="center"><img src="docs/images/looks/blueprint.png" width="260"><br>Blueprint</td>
  </tr>
  <tr>
    <td align="center"><img src="docs/images/looks/paper.png" width="260"><br>Paper</td>
    <td align="center"><img src="docs/images/looks/thermal.png" width="260"><br>Thermal</td>
    <td align="center"><img src="docs/images/looks/ghost.png" width="260"><br>Ghost</td>
  </tr>
  <tr>
    <td align="center"><img src="docs/images/looks/binary-rain.png" width="260"><br>Binary Rain</td>
    <td align="center"><img src="docs/images/looks/luminous.png" width="260"><br>Luminous</td>
    <td></td>
  </tr>
</table>

## Features

**Anything can be your wallpaper**
- Pictures: PNG, JPG, BMP, WEBP.
- Animated GIFs.
- Videos: MP4, MOV, MKV, AVI, WMV. These are decoded by Windows on your GPU, so there's no ffmpeg to install.
- Built-in animated scenes: **Crimson Eye**, **Watcher**, **Sakura**, **Target**, **Gears**, **Golden Waves**, **Nebula**, **Banner**, **Spectrum**, **Synthwave**, **Plasma**, **Fire** and **Rings**, plus **Void**, an empty canvas for effects only.
- **Formula:** type a math expression and it becomes the wallpaper.
- **Follow mouse:** the eyes follow your cursor, the HUD chases it, the waves ripple under it, the nebula leans toward it, the banner heats up around it, and the cherry tree's wind blows its way. Formulas can use it too. It's one switch per profile.
- **Fill, Fit or Stretch:** fill the screen and crop, show the whole picture or video with bars, or stretch it to your screen's exact shape.
- Drag a file onto the settings window and that's it.

**Make it yours**
- **Characters:** ten character sets (Classic, Detailed, Blocks, Katakana, Binary, Hex and more), or type your own.
- **Font:** any monospace font installed on your PC, with size, bold, letter spacing and line spacing.
- **Color:** one color, the picture's own colors, a two-color gradient, or an animated rainbow.
- **Effects:**
  - Neon glow.
  - CRT scanlines.
  - Vignette.
  - Flicker.
  - Digital rain.
  - Wave distortion.
  - Edge lines that trace outlines with `/ | \ -`.
  - Dithering.
  - A pixel backdrop behind the text.
- **Tone:** brightness, contrast, gamma and invert.
- **Profiles:** as many as you like. Switch between them from the app or the tray.

**Polite by default**
- Pauses while a fullscreen app runs, while the desktop is covered, or on battery.
- Can start with Windows.
- Lives in the tray: right-click to pause, switch profile or quit.

## Getting started

### Download (easiest)

1. Grab the latest zip from **[Releases](https://github.com/Jotakie/phosphor/releases/latest)** and unzip it anywhere.
2. Run **`phosphor.exe`**.

That's it: no installer, and nothing else to install. If Windows shows *"Windows protected your PC"*, that's SmartScreen being careful with a new app that isn't code-signed. Click **More info**, then **Run anyway**.

### Build from source

You'll need Windows 10 or 11 and [Rust](https://rustup.rs).

```powershell
git clone https://github.com/Jotakie/phosphor.git
cd phosphor
cargo build --release
.\target\release\phosphor.exe
```

Either way, the settings app opens and the wallpaper starts. Pick a profile on the left, drop a picture or video onto the window, and start playing with sliders.

Closing the window **doesn't** stop the wallpaper; it keeps going in the tray (the `▲` next to the clock). To stop it, right-click the tray icon and choose **Quit**, or press **Stop** in the app.

### Making a release zip

```powershell
.\scripts\release.ps1
```

This builds both programs and puts `phosphor.exe`, `phosphor-engine.exe`, the README, the license and the changelog in `dist\`. It also strips every path from your machine out of the programs: by default Rust bakes in where your dependencies live, which includes your Windows user name. The script checks the result and refuses to package if anything slipped through.

## How light is it, really?

I measured these on an ordinary 4-core desktop CPU at 1080p and the default 20 fps. They come from exact CPU cycle counts and are shown as a share of the whole CPU, which is what Task Manager shows.

| Wallpaper | CPU |
|---|---|
| Still picture | **0.04%** |
| Paused (fullscreen game, covered desktop) | **0%** |
| Plasma, Rings or Fire scene | 0.2–0.5% |
| Crimson Eye, Sakura, Gears, Spectrum and the other 0.4 scenes | 0.2–0.9% |
| A formula wallpaper (the default one) | ~0.8% |
| Digital rain over a still image | ~0.5% |
| 720p video, 14 px font | 1.5% |
| 720p video, 7 px font (480×135 characters) | 1.7% |

RAM is about 35–50 MB, or around 90 MB while a video is decoding on the GPU. The settings window uses about 80 MB, and only while it's open.

## How it works

```mermaid
flowchart LR
    A[Picture / GIF / video / scene] -->|"GPU decode + downscale<br/>(Media Foundation)"| B[Small image]
    B --> C["Character grid<br/>(one glyph + color per cell)"]
    C -->|"~100 KB per frame"| D["Pixel shader<br/>(Direct3D 11)"]
    D --> E[Behind your desktop icons]
```

The whole trick is that the CPU never touches full-resolution pixels:

1. **Shrink first.** Videos are decoded and scaled on the GPU to roughly one pixel per character column, before the CPU ever sees them.
2. **Think in characters.** Each frame becomes a grid of about 15,000 cells. For each cell the engine picks a character and a color, using lookup tables and no divisions. If the picture hasn't changed, last frame's grid is reused.
3. **Let the GPU draw.** The grid goes up as a tiny texture. One pixel shader then draws every glyph, plus glow, scanlines, vignette and wave, in a single pass.
4. **Sleep properly.** Frames are paced with a high-resolution waitable timer. The engine never spins, and it runs at below-normal priority.

The wallpaper window lives where other wallpaper engines put theirs: inside the `WorkerW` layer that Explorer keeps behind the desktop icons.

It's two programs:

| Program | What it does |
|---|---|
| `phosphor-engine.exe` | The wallpaper itself and the tray icon. No GUI toolkit, about 1.5 MB. |
| `phosphor.exe` | The settings app, built with [egui](https://github.com/emilk/egui), with a live preview. |

They talk through `%APPDATA%\Phosphor\settings.toml`, which the engine hot-reloads.

## Your wallpaper always comes back

This is the part most wallpaper tools get wrong, so it got extra care:

- **Normal quit** (tray, Stop button, or *Restore my normal wallpaper*): the engine puts your wallpaper back on the way out.
- **Crash or Task Manager:** a tiny watchdog process (0% CPU, about 7 MB) notices the engine is gone and restores the wallpaper.
- **The original picture file was deleted:** Windows keeps showing a cached copy, but re-applying the deleted file fails silently. So the engine saves a copy at startup and restores from that.
- **Slideshows** keep running, and solid colors stay solid.
- **Something still looks off?** Run `phosphor-engine.exe --restore`.

## FAQ

**A video won't play.**
MP4 with H.264 always works. HEVC, AV1 and VP9 need the matching free codec extension from the Microsoft Store. The exact reason is in the log: *Open log* on the System tab.

**The wallpaper doesn't show up at all.**
Check `%APPDATA%\Phosphor\engine.log`. Some Windows 11 24H2 builds rearranged the desktop layers; if you're on one and it doesn't work, please open an issue and include the log.

**Can I use my own characters?**
Yes. Type them into the *Characters* box, ordered from darkest to brightest. Any characters your font has will work.

**Multiple monitors?**
It can cover the main screen or stretch across all of them. A different wallpaper per monitor is on the roadmap.

**Why is it Windows-only?**
The parts that make it light (Media Foundation, Direct3D 11, the WorkerW layer) are all Windows APIs. A port would need its own versions of those.

## Project layout

```
src/
├─ bin/engine.rs     desktop layer, tray, hot reload, auto-pause, watchdog
├─ main.rs, gui/     settings app (theme, widgets, live preview, --screenshot)
├─ gpu.rs            Direct3D 11 renderer and HLSL shader
├─ pipeline.rs       image → character grid (tone, dither, edges, colors, rain)
├─ canvas.rs         glyph atlas and CPU compositor (preview and fallback)
├─ media/            pictures, GIFs, Media Foundation video, built-in scenes
│  └─ scenes/        eye, sakura, gears, waves, formula parser and the other 0.4 scenes
├─ player.rs         frame timing: only draws when something changed
├─ restore.rs        wallpaper backup and restore
├─ settings.rs       profiles and settings (TOML)
└─ presets.rs        character sets, looks, starter profiles
examples/
├─ bench.rs          cost of every look
├─ probe.rs          play a source, save a 1080p PNG
├─ gif.rs            render the README GIFs and stills
└─ make_test_video.rs  synthetic H.264 clip for testing
```

Every image on this page was rendered by the engine itself. [CONTRIBUTING.md](CONTRIBUTING.md) has the exact commands to rebuild them.

## Roadmap

- [ ] A different wallpaper on each monitor
- [ ] Keep video frames on the GPU end to end (roughly halves video CPU)
- [ ] Audio-reactive effects
- [x] Interactive scenes that follow the mouse
- [x] Wallpapers from math formulas
- [ ] Schedules (a different profile by time of day)
- [ ] Share profiles as files
- [x] Prebuilt releases

See [CHANGELOG.md](CHANGELOG.md) for what changed in each version.

## Contributing

Bug reports, new looks and new scenes are all very welcome; [CONTRIBUTING.md](CONTRIBUTING.md) has the details. The one house rule: if you add an effect, run the benchmark before and after and include the numbers in your PR. Keeping this thing light is the whole point.

## License

[MIT](LICENSE). Do what you like with it, and if you make something cool, I'd love to see it.

---

<div align="center">

**Like it?** A ⭐ on GitHub is the easiest way to help Phosphor reach more desktops.<br>
Made a look you love? [Share it in an issue](https://github.com/Jotakie/phosphor/issues/new/choose): the best ones might become built-in.

</div>
