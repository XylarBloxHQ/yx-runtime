<p align="center">
  <img src="docs/cover.webp" width="100%" alt="yx: a heap of blocks made of small lamps comes apart, turns and closes again, next to a black and white ink drawing">
</p>

# yx

> **XylarBloxHQ runtime edition.** yx was created by [yx (usbstarzz-ux)](https://github.com/usbstarzz-ux/yx), a member of the XylarBlox team. All credit for the original runtime goes to its creator. This repository maintains XylarBlox-specific adaptations under the original MIT license. See [integration notes](docs/xylarblox-runtime.md) for what is supported and what still needs validation.

yx plays Roblox on Linux and FreeBSD, on PCs and on ARM computers, with its own launcher and its own runtime. It runs the official Mac version of Roblox, unchanged. On a real Mac it is a launcher for Roblox's own app. It is written from scratch in Rust, uses no other packages and has no code from Wine or from any other launcher, runtime or translator.

**Linux PC**

```sh
curl -fsSL https://raw.githubusercontent.com/XylarBloxHQ/yx-runtime/main/install.sh | sh
```

**ARM computer with Linux**

```sh
curl -fsSL https://raw.githubusercontent.com/XylarBloxHQ/yx-runtime/main/install-arm.sh | sh
```

**Mac**

```sh
curl -fsSL https://raw.githubusercontent.com/XylarBloxHQ/yx-runtime/main/install-mac.sh | sh
```

**FreeBSD**

```sh
fetch -qo - https://raw.githubusercontent.com/XylarBloxHQ/yx-runtime/main/install-bsd.sh | sh
```

<p align="center">
  <img src="docs/launcher.webp" width="720" alt="The yx launcher with its moving blocks, the Play button, the choice between Quality, Balanced and Max FPS, the switches for graphics, frame rate, servers, VR and what yx opens, and what the PC is made of">
</p>

> [!WARNING]
> **yx is young.** Real games have so far been played with it on one PC, with an NVIDIA card and Wayland. Everything else has only been tried by machines:
> - **ARM and FreeBSD:** Roblox starts and shows its sign-in page, on servers and virtual machines without a graphics card.
> - **Macs:** the launcher works, with a stand-in for Roblox.
> - **VR:** works with simulated headsets.
> - **AMD and Intel cards** have not been tried with Roblox yet.
>
> How many fps the modes bring in a game has not been measured either. If yx works for you, or doesn't, please [say so](https://github.com/XylarBloxHQ/yx-runtime/issues). `yx report` prints what helps, without names, addresses and links.

yx is not made or endorsed by Roblox.

[What's new](#whats-new-in-013) · [Install](#install) · [Modes](#quality-balanced-or-max-fps) · [VR](#vr) · [Speed](#speed) · [Servers and ping](#servers-and-ping) · [Graphics cards](#graphics-cards) · [Fair play](#fair-play) · [Remove](#update-and-remove)

## What's new in 0.1.3

- **VR:** play on a big screen in your headset, with its controllers as a gamepad.
- **ARM computers, FreeBSD and Macs,** each with an install line of its own.
- **Older systems:** Debian 12, Ubuntu 22.04 and others with an older glibc, graphics drivers from 2024 on, and Linux kernels from 2019 on.
- **You choose what yx opens:** the launcher, Roblox, or both.
- **Back to your last game** with one click.
- **yx updates itself.**
- **The frame limit is 9999,** and a click on it goes through the usual lower ones.
- **Less memory and less work:** Roblox's downloaded files no longer sit in RAM, half a gigabyte on the test PC, and its menus no longer draw pictures that nobody sees.

Everything, with the fixes, is in [CHANGELOG.md](CHANGELOG.md).

## Install

On Linux and FreeBSD you need a 64-bit computer, a Wayland or X11 desktop and a [graphics card with a recent driver](#graphics-cards). Roblox itself (166 MB) comes from Roblox's own servers when you press "Install and play".

### Linux PCs: Arch, Debian, Ubuntu, Fedora, openSUSE and Void

One line for all of them, and for the systems based on them, such as CachyOS, Manjaro, Mint, Pop!_OS, Nobara and Rocky:

```sh
curl -fsSL https://raw.githubusercontent.com/XylarBloxHQ/yx-runtime/main/install.sh | sh
```

It downloads yx (4 MB), checks it, puts it into `~/.local/bin` and into your menu. If something is missing, it goes on in this order:

1. **Your system's packages:** `pacman`, `apt`, `dnf`, `zypper` or `xbps`. Only this step asks for your password.
2. **Ready-made libraries** (3 MB) from yx's own release, for what your system has no package for. They go into `~/.local/share/yx/lib`, and only yx uses them.
3. **From source:** if the ready-made yx does not start on your system, the installer builds it. It gets Rust for that if you have none, and removes it again.

Start it without `sudo`. Two switches, put in front of `sh`: `YX_PACKAGES=no` leaves your system's packages alone and goes straight to step 2, and `YX_SOURCE=yes` builds yx from source in any case. Systems with musl instead of glibc cannot run it.

On Debian 12, also look at the [graphics driver](#graphics-cards): its own is too old. Ubuntu 22.04 and older have no ffmpeg that is new enough for videos inside Roblox. The rest works there.

### ARM computers with Linux

```sh
curl -fsSL https://raw.githubusercontent.com/XylarBloxHQ/yx-runtime/main/install-arm.sh | sh
```

The line first checks whether your computer can run Roblox, then does the same as the one above, on the same systems. You get the version of Roblox that was made for Apple's own chips, so nothing has to be translated.

- **Processor:** Cortex-A55, Cortex-A76, Neoverse N1, Snapdragon 8cx and X, Ampere Altra, Apple M1, and newer ones. A Raspberry Pi 4 is too old for Roblox.
- **Graphics:** the [driver](#graphics-cards) decides here too. A Raspberry Pi 5 has the right processor, but its graphics driver lacks what Roblox needs.

### Macs

```sh
curl -fsSL https://raw.githubusercontent.com/XylarBloxHQ/yx-runtime/main/install-mac.sh | sh
```

For macOS 11 or newer, on Intel and Apple's own chips. It puts yx into your Applications. There, yx is only a launcher: it gets Roblox's own app from Roblox and keeps it up to date, with the modes, the frame limit, Play links and your last game. macOS runs the game itself, so it is as fast as without yx, apart from the settings. If you have Roblox already, that one stays as it is, because yx keeps its own copy.

### FreeBSD

```sh
fetch -qo - https://raw.githubusercontent.com/XylarBloxHQ/yx-runtime/main/install-bsd.sh | sh
```

For FreeBSD 14 and 15 on a 64-bit PC. yx runs there through FreeBSD's own support for Linux programs. The line turns that on, installs the packages it needs and asks for a password for both. Microphones and videos inside Roblox do not work there.

### NixOS

Try it without installing:

```sh
nix --extra-experimental-features 'nix-command flakes' run github:XylarBloxHQ/yx-runtime
```

Keep it, and add it to your menu:

```sh
nix --extra-experimental-features 'nix-command flakes' profile install github:XylarBloxHQ/yx-runtime
yx setup
```

Or put it into the flake of your system:

```nix
inputs.yx.url = "github:XylarBloxHQ/yx-runtime";
```

and into one of its modules, with `inputs` passed to it:

```nix
environment.systemPackages = [ inputs.yx.packages.${pkgs.system}.default ];
```

### Gentoo

The line above works here too. To build yx yourself:

```sh
sudo emerge --ask --noreplace dev-vcs/git dev-lang/rust-bin net-misc/curl dev-libs/wayland \
    x11-libs/libxkbcommon media-libs/freetype media-libs/fontconfig media-libs/vulkan-loader \
    media-libs/libjpeg-turbo media-libs/libwebp media-video/pipewire media-libs/alsa-lib \
    media-libs/libglvnd media-video/ffmpeg media-fonts/liberation-fonts x11-libs/libX11 \
    x11-libs/libXi x11-libs/libXrandr x11-libs/libXcursor x11-libs/libXext
git clone https://github.com/XylarBloxHQ/yx-runtime
cd yx-runtime
cargo build --release
install -Dm755 target/release/yx ~/.local/bin/yx
~/.local/bin/yx setup
```

### From source

On any other Linux, build it like on Gentoo, from `git clone` on. It needs Rust and a C linker. `yx check` then says which libraries are missing.

### Tested before every release

Upstream yx's release checks try each installer on Arch, Artix, CachyOS, Manjaro, Debian 12 and 13, Ubuntu 20.04 to 26.04, Mint 22, Fedora, Rocky 9, openSUSE Tumbleweed, Void and Nix, and on ARM on Debian 13, Ubuntu 26.04, Fedora and Nix; once more without any packages and once from source. On all but Nix, the launcher then has to open and react to the mouse. On Ubuntu 22.04, on an ARM computer, and on FreeBSD 14.5 and 15.2, Roblox itself has to reach its sign-in page. On two Macs, one with Intel and one with Apple's own chip, the launcher has to start and end a stand-in for Roblox. None of these machines has a graphics card for games.

## What yx opens

"yx opens" in the launcher decides what happens when you click yx in your menu:

- **Launcher:** the launcher, which closes when you press Play.
- **Roblox:** Roblox at once. If there is an update, you see the launcher until it is done.
- **Both:** Roblox and the launcher, which then stays open.

A right-click on yx in the menu always offers the launcher, and so does `yx launcher`. If you played before, the launcher has a button that takes you back to your last game.

## Quality, Balanced or Max FPS

The launcher reads your graphics card, processor and memory and shows them on the left. Click a mode, and it picks the settings for them:

| | Quality | Balanced | Max FPS |
|---|---|---|---|
| Roblox's graphics level | 8 to 10 | 4 to 7 | 10 or 1, see below |
| Roblox's "optimize for" | quality | balance | speed |
| Textures | the sharpest, unless the card is weak | Roblox decides | as sharp as your card takes them easily |
| Smooth edges | Roblox decides | Roblox decides, off on a weak card | off |
| Grass, updates of the light, fine shapes | Roblox decides | Roblox decides | off or as simple as possible |

Max FPS opens a second bar:

- **Keep max distance:** you still see far, and only the effects go.
- **Scale it down:** the short view too, for the most fps.

Click the chosen mode again to go back to what you had set in Roblox's own menu.

For this, yx sets two things Roblox has made for it: the graphics settings you also find in Roblox's menu, and a file with [fast flags](https://devforum.roblox.com/t/allowlist-for-local-client-configuration-via-fast-flags/3966569), only from the list Roblox allows. That file, `ClientSettings/ClientAppSettings.json`, lies in the app's folder, next to the program. yx never overwrites one you made yourself, and removes its own when a mode does not need it.

Roblox does not explain its flags. What they do, and that the view stays far, comes from what others found out. That Roblox reads them is checked here, how a game looks and runs with them is not yet.

## VR

"Play in: VR" in the launcher shows Roblox in your headset: on a screen 3.2 metres wide, 2.5 metres in front of you, in a dark room. The headset's controllers work like a gamepad, with vibration. Press both sticks down for a second to bring the screen in front of you again.

It needs VR software that speaks OpenXR, such as SteamVR, Monado or WiVRn. If there is none, or the headset goes away, Roblox goes on in its window and yx tells you why.

**This is a screen, not a world you stand in.** Roblox's Mac app has no VR of its own, so there is no picture for each eye and your hands are not in the game. yx cannot add that without changing Roblox, and it doesn't do that. It has been tested with simulated headsets, never with a real one, and it is not there on Macs.

## Speed

Measured on one PC: Ryzen 7 7800X3D, RTX 5050, 16 GB of RAM, 1920×1080 at 200 Hz. Yours will differ.

**Start** (the middle of 9 starts for the launcher and 15 for Roblox, which was already installed)

| | After |
|---|---|
| The launcher's window | 0.01 s |
| Roblox's window | 0.6 s |
| Roblox's sign-in page | 0.8 s |

**While it runs**, without a frame limit

| | Processor | RAM | Graphics card | Fps |
|---|---|---|---|---|
| Launcher, while its picture moves | 10 % of a core | 29 MB | not used | |
| Roblox, sign-in page | 0.3 cores | 0.7 GB | 0.2 ms per picture | 400 |
| Roblox, in games | 1.0 to 2.6 cores | 1.1 to 2.2 GB | 0.3 to 1.0 ms per picture | 440 to 980 |

The last line is from 23 minutes in real games with yx 0.1.2; its numbers are averages of three to five minutes each. In a game, Roblox draws as many pictures as the PC can, so the processor works hard. In its menus, yx stops at twice your screen's rate. "Screen" in the launcher stops at your screen's own rate everywhere, or click it for a fixed number.

**Compared with others**, on the same PC with the same Roblox (0.751), from the start command to the sign-in page, both at 60 fps there. Times are the middle of 16 starts with yx and 7 with Quadra:

| | yx 0.1.0 | Quadra (December 2026) |
|---|---|---|
| Sign-in page is there after | 0.8 s | 9.6 s |
| RAM there, all processes together | 0.6 GB | 1.3 GB |
| Processor there | 5 % of a core | 6 to 7 % of a core |

yx 0.1.3 starts just as fast. Fps in games have not been compared yet, and neither has Sober. Both will be added here when they are measured.

After each game, yx writes its own numbers to the end of `~/.local/share/yx/logs/roblox.log`: pictures a second, how even they came, and whether the graphics card or the processor was the slow part. The launcher shows the average of your last session.

## Servers and ping

Roblox alone decides which server you get. It measures how far you are from its locations, but friends in a game and full servers count for more, and it has no setting for a region. **No launcher can promise you a server in your region.** What yx does:

- Roblox's own distance measurement gets correct times, so it knows what is near you.
- **"Servers: Near"** in the launcher: if Roblox picks a server that is 60 ms or more away and clearly farther than the nearest location, yx asks it for other public servers of the same game, up to four, and stays on the nearest it saw. It uses the links Roblox has for joining a server. Your own choice, friends' games and private servers are left alone. It is off at first, because changing servers takes some seconds and has not been tried in many games yet.
- The game's packets are marked as urgent. Wi-Fi cards and routers that look at the mark let them pass first.
- If your server is much farther away than the nearest location, yx shows a notification. Leaving and joining again, or picking another server on the game's page, can then help.
- When the graphics card is the limit, yx keeps the game from working ahead, so your mouse shows up sooner: in Roblox under heavy load, 49 ms became 25 ms at 40 fps.

## Graphics cards

| Card | Driver | State |
|---|---|---|
| NVIDIA GTX 16 and RTX | 550 or newer | yx is made and tested on an RTX 5050 with driver 595 |
| NVIDIA GTX 900 and 10 | 550 or newer | tested only by treating the RTX 5050 like one |
| AMD | Mesa 24.0 or newer | **never run on a real card.** AMD's driver accepts everything yx sends it for 17 generations of cards |
| Intel, ARM and others | Vulkan 1.3 | not tried |
| Older ones | OpenGL 4.1 | slower |

`yx check` says whether your computer has everything. If the driver is too old or lacks something, yx uses OpenGL, which is slower.

**Debian 12** has older drivers than that. For AMD, take Mesa from [backports](https://backports.debian.org/Instructions/). For NVIDIA, take the driver from [NVIDIA's own repository](https://docs.nvidia.com/datacenter/tesla/driver-installation-guide/debian.html). Debian 13's drivers are new enough.

## Fair play

- **Roblox's program stays as it is.** yx changes none of its files and nothing in its memory, and its checks get honest answers. There is no Apple hardware here and no serial number is made up. It does name a macOS version, because programs choose their functions by it. The only file yx adds is the one with fast flags for the [modes](#quality-balanced-or-max-fps).
- **Roblox may still refuse it one day**, or an update may break it. Then nothing is done to get around that. For the first try, a second account is the calmer choice.
- Asked about the unmodified Mac app on Linux, a Roblox employee [wrote in December 2026](https://devforum.roblox.com/t/5027773/35) that compatibility layers do not break the terms as long as they don't change the app, don't pass on its files and don't enable forbidden behaviour. yx keeps to that.
- **Your login stays on your PC**, in `~/.local/share/yx`. It is not encrypted there, so treat that folder like a password. yx uses it for one thing only: to ask Roblox for a game's servers, as the website does.

## What does not work

- Voice chat has not been tested.
- There is no built-in browser. The page with a game's servers is yx's own. Other pages open in your browser, and Join there goes on in the Roblox that is already open.
- Cameras, contacts and photos are reported as not there.
- X11: writing Chinese, Japanese or Korean with an input method, and the mouse of a drawing tablet or a virtual machine while it turns the camera.
- 32-bit systems, and systems with musl.

## Commands

| Command | What it does |
|---|---|
| `yx` | opens [what you chose](#what-yx-opens) |
| `yx launcher` | opens the launcher |
| `yx play [link]` | starts Roblox, after an update if there is one |
| `yx update` | only updates yx and Roblox |
| `yx setup` | puts yx into your menu |
| `yx check` | says what your computer lacks (`yx check all`: for Wayland and X11) |
| `yx report` | prints what helps to find a problem, without names, addresses and links |
| `yx program.app` or `program.exe` | runs another Mac or 64-bit Windows program. Many don't work yet |

The last one is not there on Macs, and Windows programs need a PC. On a Mac, the command is `/Applications/yx.app/Contents/MacOS/yx`.

## Update and remove

**yx updates itself:** when it opens, it looks for a new version on GitHub, checks it and uses it from the next start on. A yx from Nix or one you built stays as it is; there, the launcher only says that a new version is out. For Nix, that is `nix profile upgrade yx`.

**Roblox updates itself** too, while the launcher is open. If a new version does not start, yx goes back to the last one that did and waits for a newer yx.

To remove yx, turn off "Open Play links from the website" in the launcher first. Then, on Linux and FreeBSD:

```sh
rm ~/.local/bin/yx ~/.local/share/applications/yx.desktop ~/.local/share/icons/hicolor/*/apps/yx.*
rm -r ~/.local/share/yx ~/.config/yx
```

On a Mac:

```sh
rm -r /Applications/yx.app ~/Library/Application\ Support/yx
```

The last line of each also deletes yx's Roblox, and on Linux and FreeBSD its settings and your login.

## Working on it

[docs/source.md](docs/source.md) says what each file does, [docs/mac.md](docs/mac.md) how the Mac side fits together and how to test it, and [docs/mac-net.md](docs/mac-net.md) where logins are kept.

## License

[MIT](LICENSE): you may use, change and share yx, as long as the license text stays with it. Roblox is not part of yx and has its own terms. The ready-made libraries keep their own licenses, which come with them in `licenses`.

The drawing in the cover is not ours and not under this license. It is from a wallpaper with the mark of wallpaperswide.com, and we don't know the artist. If it is yours, please open an issue: we name you or take it down.
