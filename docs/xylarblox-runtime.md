# XylarBlox runtime integration

This distribution is based on yx v0.1.3, upstream revision
`8e4abf5d6fe8e96491887be12bd0bd7ab68452d0`. The original developer is
[yx (usbstarzz-ux)](https://github.com/usbstarzz-ux/yx), a member of the
XylarBlox team. Preserve the upstream copyright and MIT license.

## Launcher contract (Linux)

- Runtime executable: `yx` (build with `cargo build --release --locked`).
- Official XylarBlox distribution: `https://github.com/XylarBloxHQ/yx-runtime`.
- `yx --version`: executable version and build identifier.
- `yx --xylarblox-capabilities`: Linux integration contract marker for the patched executable.
- `yx check`: host dependency diagnostics; `yx report`: diagnostic report.
- `yx play [roblox-player:…]`: yx-managed Roblox install/update and launch.
- `yx /absolute/path/Roblox.app [roblox-player:…]`: run an already-installed
  macOS application on Linux; the caller must manage the client installation.
- `XDG_DATA_HOME`, `XDG_CONFIG_HOME` and `YX_HOME`: installation and user-data
  locations. By default Linux uses `$XDG_DATA_HOME/yx/home` (or
  `~/.local/share/yx/home`). These are storage settings, not a sandbox or
  multi-account isolation guarantee.
- `YX_ALLOW_CLIPBOARD=0`: the AppKit clipboard remains process-local.
- `YX_ALLOW_MICROPHONE=0`: the emulated CoreAudio layer excludes input devices
  and refuses capture streams. Output is unchanged.
- Both privacy switches default to the upstream behavior when absent. Set before
  launch. These switches are not an OS-level security boundary, are Linux-only,
  and must be validated before advertising them as consumer privacy guarantees.
- `YX_VIDEO_MEMORY_LIMIT_MIB`: optional budget cap, never raises detected memory.
- `YX_RENDER_SCALE`: Wayland render resolution as a percentage of the native resolution.
  Accepts 50 to 100 and defaults to 100. With `wp_viewporter`, yx scales the
  guest display and pointer coordinates together and fits the entire buffer
  to the compositor's window.
- `YX_SYNC=on|off`: requests synchronized or unsynchronized presentation on Metal and OpenGL, with compositor/driver constraints.
- Keep yx's own existing `YX_METAL`, `YX_FPS`, `YX_BOOST` and `YX_MENUS` settings;
  do not pass Rosemary-only variables or reuse its prefix as a yx home.

## Rosemary-XBHQ parity review

| Previous behavior | yx status in this adaptation |
| --- | --- |
| Host clipboard control | Independent AppKit implementation; needs manual X11/Wayland testing. |
| Microphone control | Independent CoreAudio implementation; needs PipeWire/ALSA testing. |
| Fullscreen file chooser | Portal parent set from active or explicitly supplied X11 window; Wayland xdg-foreign v2 export added, with fallback on unsupported compositors. |
| Persistent data | Honor XDG data directory for Linux emulated home; atomic private writes use unique temporary files. |
| Main-thread workload, OpenGL/Metal, display sync, refresh, VRAM | Existing yx tuning retained, optional display sync extended to OpenGL and video-memory budget cap added. Performance and presentation still need testing. |
| Wayland shift lock and first-key layout | Pointer-lock focus reacquisition and release adjusted; first-key layout path retained; game/regression testing pending. |
| Host name and local network restriction | Not implemented here; launcher must not silently launch when those restrictions are required. |
| WebKit bridge | Not ported; sign-in and web pages need live testing. |
| Roblox Studio | Not claimed or validated by yx; launcher must not advertise it as supported. |

No Rosemary GPL-3.0 source code was incorporated. Adaptations are written against
existing yx interfaces. No runtime should be selected silently as a substitute
for restrictions it does not support.

## XylarBlox launcher testing

The accompanying XylarBlox launcher patch adds yx as an experimental Player
option beside Rosemary and Android. It downloads the native archive and verifies
the published SHA-256, uses a dedicated yx home, and launches the installed Mac
Roblox application directly. To install or replace the managed runtime with the
latest published build, use **Install or update yx** in the launcher's runtime
manager. Use `XYLARBLOX_YX_EXECUTABLE=/absolute/path/to/yx`
to test a local build before the first release. Player launch can be stopped
through the existing process controls. The app installation is shared with
Rosemary, but their sign-in and settings directories are not. Studio remains
Rosemary-only. Unsupported privacy and session controls block yx launch rather
than being silently ignored. Flatpak, update/repair UI parity and multi-account
isolation are not complete. Do not remove Rosemary until testing is complete.

Build and test on X11 and Wayland, Intel Iris Xe, AMD and NVIDIA, with actual
Roblox sign-in, join, focus/shift-lock, non-US keyboard layout, display
refresh, fullscreen file chooser, and audio/clipboard controls. Verify updates
from the new repository and the XylarBlox download/progress UI before release.
Upstream automated checks and game results are not results for this edition.

## Blood rasterizer

Linux glibc builds on x86-64 and arm64 link the Blood 0.0.28 coverage pass
statically. It processes four rows at a time and reuses a bounded scratch
buffer. Rust handles smaller masks, even-odd fills and the final blending.
The source build requires Clang 16 or newer. From the repository root, run:

```sh
BLOOD=$(sh blood/bootstrap.sh "$PWD/target/blood")
export BLOOD
cargo build --release --locked
```

You can also put Blood 0.0.28 on `PATH` or set `BLOOD` to its absolute path.
Other targets use Rust coverage.
