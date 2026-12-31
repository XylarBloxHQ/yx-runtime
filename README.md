<p align="center">
  <img src="docs/cover.webp" width="100%" alt="yx: a heap of blocks made of small lamps comes apart, turns and closes again, next to a black and white ink drawing">
</p>

# yx

yx plays Roblox on Linux with its own launcher and its own runtime. It runs the official Mac version of Roblox, unchanged. It is written from scratch in Rust, uses no other packages and has no code from Wine or from any other launcher, runtime or translator.

```sh
curl -fsSL https://raw.githubusercontent.com/usbstarzz-ux/yx/main/install.sh | sh
```

<p align="center">
  <img src="docs/launcher.webp" width="720" alt="The yx launcher with its moving blocks, the Play button, the choice between Quality, Balanced and Max FPS, and what the PC is made of">
</p>

> [!WARNING]
> **yx is young.** Roblox has so far run on one PC with it, with an NVIDIA card and Wayland. AMD and Intel cards have not been tried with Roblox yet. How many fps the modes bring in a game has not been measured yet either.

yx is not made or endorsed by Roblox.

[What's new](#whats-new-in-012) · [Install](#install) · [Modes](#quality-balanced-or-max-fps) · [Speed](#speed) · [Servers and ping](#servers-and-ping) · [Graphics cards](#graphics-cards) · [Fair play](#fair-play) · [Remove](#update-and-remove)

## What's new in 0.1.2

- **Quality, Balanced or Max FPS** in the launcher, picked for your card, processor and memory. Max FPS asks whether you want to keep seeing far.
- **Private servers** open inside Roblox. Before, a click on them left it stuck.
- **Near servers:** when Roblox picks a server far away, yx can ask for a closer one.
- **X11** works, not only Wayland.
- **Roblox updates itself** while the launcher is open, and yx goes back to the last version that worked if a new one does not start.
- **The installer** gets what is missing from your system's packages, from yx's own ready-made libraries, or builds yx from source.
- **Less memory** and a logo for your menu.

Everything, with the fixes, is in [CHANGELOG.md](CHANGELOG.md).

## Install

You need a 64-bit PC, a Wayland or X11 desktop and a [graphics card with a recent driver](#graphics-cards). Roblox itself (166 MB) comes from Roblox's own servers when you press "Install and play".

### Arch, Debian, Ubuntu, Fedora, openSUSE and Void

One line for all of them, and for the systems based on them, such as CachyOS, Manjaro, Mint, Pop!_OS, Nobara and Rocky:

```sh
curl -fsSL https://raw.githubusercontent.com/usbstarzz-ux/yx/main/install.sh | sh
```

It downloads yx (4 MB), checks it, puts it into `~/.local/bin` and into your menu. If something is missing, it goes on in this order:

1. **Your system's packages:** `pacman`, `apt`, `dnf`, `zypper` or `xbps`. Only this step asks for your password.
2. **Ready-made libraries** (3 MB) from yx's own release, for what your system has no package for. They go into `~/.local/share/yx/lib`, and only yx uses them.
3. **From source:** if the ready-made yx does not start on your system, the installer builds it. It gets Rust for that if you have none, and removes it again.

Start it without `sudo`. Two switches, put in front of `sh`: `YX_PACKAGES=no` leaves your system's packages alone and goes straight to step 2, and `YX_SOURCE=yes` builds yx from source in any case. Systems with musl instead of glibc cannot run it.

On Debian, also look at the [graphics driver](#graphics-cards): its own is too old. Ubuntu 22.04 and older have no ffmpeg that is new enough for videos inside Roblox. The rest works there.

Before every release, the installer is tried on Arch, Artix, CachyOS, Manjaro, Debian 12 and 13, Ubuntu 20.04 to 26.04, Mint 22, Fedora, Rocky 9, openSUSE Tumbleweed, Void and Nix, once without any packages and once from source. On all but Nix, the launcher then has to open on an X11 screen and react to the mouse. Those machines have no graphics card, so Roblox itself is not part of that test.

### NixOS

Try it without installing:

```sh
nix --extra-experimental-features 'nix-command flakes' run github:usbstarzz-ux/yx
```

Keep it, and add it to your menu:

```sh
nix --extra-experimental-features 'nix-command flakes' profile install github:usbstarzz-ux/yx
yx setup
```

Or put it into the flake of your system:

```nix
{
  inputs.yx.url = "github:usbstarzz-ux/yx";

  # in the modules of your system, with `inputs` passed to them:
  environment.systemPackages = [ inputs.yx.packages.x86_64-linux.default ];
}
```

### Gentoo

The line above works here too. To build yx yourself:

```sh
sudo emerge --ask --noreplace dev-vcs/git dev-lang/rust-bin net-misc/curl dev-libs/wayland \
    x11-libs/libxkbcommon media-libs/freetype media-libs/fontconfig media-libs/vulkan-loader \
    media-libs/libjpeg-turbo media-libs/libwebp media-video/pipewire media-libs/alsa-lib \
    media-libs/libglvnd media-video/ffmpeg media-fonts/liberation-fonts x11-libs/libX11 \
    x11-libs/libXi x11-libs/libXrandr x11-libs/libXcursor x11-libs/libXext
git clone https://github.com/usbstarzz-ux/yx
cd yx
cargo build --release
install -Dm755 target/release/yx ~/.local/bin/yx
~/.local/bin/yx setup
```

### From source

On any other system, build it like on Gentoo, from `git clone` on. It needs Rust and a C linker. `yx check` then says which libraries are missing.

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

## Speed

Measured on one PC: Ryzen 7 7800X3D, RTX 5050, 16 GB of RAM, 1920×1080. Yours will differ.

**Start** (the middle of 8 starts for the launcher and 16 for Roblox, which was already installed)

| | After |
|---|---|
| The launcher's window | 0.01 s |
| Roblox's window | 0.6 s |
| Roblox's sign-in page | 0.8 s |

**While it runs**

| | Processor | RAM | Graphics card | Fps |
|---|---|---|---|---|
| Launcher, while its picture moves | 8 % of a core | 25 MB | not used | |
| Roblox, sign-in page | 5 % of a core | 0.7 GB | 0.9 ms per picture | 60, Roblox's limit there |
| Roblox, home page | 1.3 cores | 0.9 GB | 1.3 ms per picture | 295 |
| Roblox, in a game | 1.7 cores | 1.1 GB | 2.2 ms per picture | 399 |

The last two lines come from single short sessions of 12 and 36 seconds, so take them as a first look. Without a limit, Roblox draws as many pictures as the PC can, so processor and card work hard. "Screen" in the launcher stops at your screen's own rate and saves both.

**Compared with others**, on the same PC with the same Roblox (0.751), from the start command to the sign-in page. Times are the middle of 16 starts with yx and 7 with Quadra:

| | yx 0.1.0 | Quadra (December 2026) |
|---|---|---|
| Sign-in page is there after | 0.8 s | 9.6 s |
| RAM there, all processes together | 0.6 GB | 1.3 GB |
| Processor there | 5 % of a core | 6 to 7 % of a core |

yx 0.1.2 is as fast (0.8 s, the middle of 20 starts) and needs less memory there than 0.1.1: 547 MB instead of 586 MB, the middle of 3 starts each.

Fps in games have not been compared yet, and neither has Sober. Both will be added here when they are measured.

After each game, yx writes its own numbers to the end of `~/.local/share/yx/logs/roblox.log`: pictures a second, how even they came, and whether the graphics card or the processor was the slow part.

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
| NVIDIA GTX 16 and RTX | 595 or newer | yx is made and tested on an RTX 5050 |
| NVIDIA GTX 900 and 10 | 570 or newer | tested only by treating the RTX 5050 like one |
| AMD | Mesa 25.0 or newer | **never run on a real card.** AMD's driver accepts everything yx sends it for 17 generations of cards |
| Intel and others | OpenGL 4.1 | slower, through OpenGL |

`yx check` says whether your PC has everything. With an older driver, yx uses OpenGL, which is slower.

**Debian** has older drivers than that. For NVIDIA, take the driver from [NVIDIA's own repository](https://docs.nvidia.com/datacenter/tesla/driver-installation-guide/debian.html). For AMD on Debian 12, take Mesa from [backports](https://backports.debian.org/Instructions/).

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
| `yx` | opens the launcher |
| `yx play [link]` | starts Roblox, after an update if there is one |
| `yx update` | only updates Roblox |
| `yx setup` | puts yx into your menu |
| `yx check` | says what your PC lacks (`yx check all`: for Wayland and X11) |
| `yx program.app` or `program.exe` | runs another Mac (Intel) or 64-bit Windows program. Many don't work yet |

## Update and remove

Roblox updates itself: the launcher looks for a new version when it opens. If a new version does not start, yx goes back to the last one that did and waits for a newer yx.

To update yx, run the install line again, or on NixOS `nix profile upgrade yx`.

To remove yx, turn off "Open Play links from the website" in the launcher first, then:

```sh
rm ~/.local/bin/yx ~/.local/share/applications/yx.desktop ~/.local/share/icons/hicolor/*/apps/yx.*
rm -r ~/.local/share/yx ~/.config/yx
```

The second line also deletes Roblox, its settings and your login.

## Working on it

[docs/source.md](docs/source.md) says what each file does, [docs/mac.md](docs/mac.md) how the Mac side fits together and how to test it, and [docs/mac-net.md](docs/mac-net.md) where logins are kept.

## License

[MIT](LICENSE): you may use, change and share yx, as long as the license text stays with it. Roblox is not part of yx and has its own terms. The ready-made libraries keep their own licenses, which come with them in `licenses`.

The drawing in the cover is not ours and not under this license. It is from a wallpaper with the mark of wallpaperswide.com, and we don't know the artist. If it is yours, please open an issue: we name you or take it down.
