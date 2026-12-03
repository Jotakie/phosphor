# Changelog

## 0.4.0: Scenes that look back

Ten new built-in scenes, wallpapers written in math, and a wallpaper that watches your cursor.

**New scenes**
- **Crimson Eye:** a huge eye that follows your mouse. It blinks (sometimes twice), its pupil breathes and narrows when you move fast, and it looks around by itself when you leave the mouse alone.
- **Watcher:** a calmer amber eye peeking out of the dark.
- **Sakura:** a cherry tree grows from a spark, blooms, turns to autumn and scatters its petals. Every cycle grows a different tree, and the wind follows your cursor.
- **Target** (the *Lock On* profile): a targeting HUD over flickering red blocks. It chases your cursor and locks on when you stop.
- **Gears** (the *Clockwork* profile): a gear train where every tooth actually meshes.
- **Golden Waves:** brushed-gold ribbons. Your cursor leaves a ripple.
- **Nebula:** two swirling clouds inside a hexagon frame, leaning toward your cursor.
- **Banner:** any word you type, up to 24 letters, in big outlined letters over a glitchy heat map.
- **Spectrum:** a scrolling spectrogram and a mirrored bar visualizer, driven by a little built-in beat.
- **Formula:** type a math expression and it becomes your wallpaper. It has variables for position, time and the mouse, 30-odd functions (including `noise` and `fbm`), RGB output, your own variable names, ten examples one click away, and friendly error messages. Formulas are compiled to bytecode once, and a formula that doesn't use `t` or the mouse is drawn once and costs nothing.

**New options**
- **Follow mouse:** a per-profile switch, on the Source card and the Motion tab. With it off, interactive scenes move on their own.
- **Fill, Fit or Stretch** right on the Source card for pictures and videos. Stretch makes any video, even a vertical phone clip, fill your screen exactly.
- **Luminous look:** original colors, extra vivid, with a soft glow. The new scenes use it by default.

**Good to know**
- Your profiles are kept. On first start, 0.4 adds ten new profiles (Crimson Eye, Watcher, Sakura, Lock On, Clockwork, Golden Waves, Nebula, Dopamine, Spectrum and Formula) next to yours.
- All the new scenes stay between 0.2% and 0.9% of a 4-core CPU.
- The engine only reads the cursor position when the scene uses it and Follow mouse is on. It never leaves your PC.

## 0.3.0: Light as a feather

The big one for performance. CPU use dropped by roughly two-thirds, and stopping the wallpaper finally puts yours back properly.

**New name:** the project is now called **Phosphor**. The programs are `phosphor.exe` and `phosphor-engine.exe`, and settings live in `%APPDATA%\Phosphor`.

**Faster**
- **GPU rendering.** Every pixel is now drawn by a Direct3D 11 pixel shader. The CPU only prepares the character grid, about 100 KB per frame. If the GPU path isn't available, it falls back to the CPU compositor.
- **Cheaper bloom.** The glow is blurred in the shader instead of on the CPU.
- **Leaner per-character work.** Two-by-two sampling, one sample for small fonts, no integer divisions, and the grid is reused when the picture hasn't changed. That's four times faster.
- **Less video copying.** Frames are only copied back to the CPU when they'll actually be drawn, and they're decoded about as wide as the character grid.
- **Cheaper built-in scenes.** They use table-based sine and palettes instead of real `sin()` calls.
- **Lower default frame rate.** New profiles default to 20 fps.
- **Lighter preview.** The settings app's preview renders at half size and pauses when the window is in the background.

**Your wallpaper comes back**
- **Missing original file:** the engine saves a copy of Windows' cached wallpaper at startup and restores from it if the original file was deleted. This was the bug: re-applying a deleted file fails silently.
- **Crash watchdog:** a tiny process restores the wallpaper if the engine crashes or is killed in Task Manager.
- **Slideshows** keep running.
- **New:** a *Restore my normal wallpaper* button, and a `phosphor-engine.exe --restore` command.

**New**
- **Clean release builds:** `scripts\release.ps1` builds without any paths from the build machine, checks for leftovers and packages a zip.
- **Synthwave scene:** a striped sun, mountains and a neon grid rolling toward you.
- **Retrowave look.**
- **Smarter auto-pause:** it now pauses whenever any maximized window covers the desktop, and this is on by default.

## 0.2.0: A real app

- **Settings app.** Profiles, 12 looks, a live preview, drag and drop, and a dark neon theme.
- **Tray engine.** It hot-reloads settings, pauses during fullscreen apps, and can start with Windows.
- **Video without ffmpeg.** Videos are decoded through Windows Media Foundation, on the GPU.
- **Effects:**
  - Glow.
  - Scanlines.
  - Vignette.
  - Flicker.
  - Digital rain.
  - Wave.
  - Edge lines.
  - Dithering.
  - Pixel backdrop.
  - Gradient and rainbow color modes.
- **Built-in scenes:** Plasma, Fire, Rings and Void.

## 0.1.0: First light

- A console program that drew a picture as ASCII art behind the desktop icons. Videos went through ffmpeg (which, it turned out, most people don't have).
