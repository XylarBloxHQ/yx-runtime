<p align="center">
  <img src="docs/launcher.png" width="720" alt="The yx launcher: a heap of blocks made of small lamps, and a Play button">
</p>

# yx

yx plays Roblox on Linux with its own launcher and its own runtime. It runs the official Mac version of Roblox, unchanged. It is written from scratch in Rust, uses no other packages and has no code from Wine or from any other launcher, runtime or translator.

> [!WARNING]
> **yx is not tuned for maximum fps yet.** For now it is set up for a good connection and good picture quality. The frame rate has no limit, but for the most fps you have to lower the graphics in Roblox's own menu.
>
> yx is also young. So far it has run on one PC, with an NVIDIA card. AMD and Intel cards, GNOME and KDE have not been tried yet.

yx is not made or endorsed by Roblox.

[Install](#install) · [Speed](#speed) · [Servers and ping](#servers-and-ping) · [Graphics cards](#graphics-cards) · [Fair play](#fair-play) · [Remove](#update-and-remove)

## Install

You need a 64-bit PC, a Wayland desktop and a [graphics card with a recent driver](#graphics-cards). Roblox itself (166 MB) comes from Roblox's own servers when you press "Install and play".

### Arch, Debian, Ubuntu, Fedora and Void

One line for all of them, and for the systems based on them, such as CachyOS, Manjaro, Mint, Pop!_OS and Nobara:

```sh
curl -fsSL https://raw.githubusercontent.com/usbstarzz-ux/yx/main/install.sh | sh
```

It downloads yx (4 MB), checks it, puts it into `~/.local/bin` and into your menu. If libraries are missing, it installs them with your system's own tool:

| System | Tool | Version |
|---|---|---|
| Arch and based on it | `pacman` | current |
| Debian and based on it | `apt` | Debian 12, Ubuntu 24.04 or newer |
| Fedora and based on it | `dnf` | current |
| Void | `xbps` | current, with glibc (not musl) |

Start it without `sudo`. It asks for your password only if something has to be installed. On Debian, also look at the [graphics driver](#graphics-cards): its own is too old.

Before every release, the installer is tried on Arch, Artix, CachyOS, Manjaro, Debian 12 and 13, Ubuntu 24.04 and 26.04, Mint 22, Fedora, Void and Nix. That proves the libraries are right, not the picture, because those machines have no screen.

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
    media-libs/libglvnd media-video/ffmpeg media-fonts/liberation-fonts
git clone https://github.com/usbstarzz-ux/yx
cd yx
cargo build --release
install -Dm755 target/release/yx ~/.local/bin/yx
~/.local/bin/yx setup
```

### From source

On any other system, build it like on Gentoo, from `git clone` on. It needs Rust and a C linker. `yx check` then says which libraries are missing.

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

Fps in games have not been compared yet, and neither has Sober. Both will be added here when they are measured.

After each game, yx writes its own numbers to the end of `~/.local/share/yx/logs/roblox.log`: pictures a second, how even they came, and whether the graphics card or the processor was the slow part.

## Servers and ping

Roblox alone decides which server you get. It measures how far you are from its locations, but friends in a game and full servers count for more, and it has no setting for a region. **No launcher can promise you a server in your region.** What yx does:

- Roblox's own distance measurement gets correct times, so it knows what is near you.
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

- **Roblox stays as it is.** yx never changes the app, and its checks get honest answers. There is no Apple hardware here and no serial number is made up. It does name a macOS version, because programs choose their functions by it.
- **Roblox may still refuse it one day**, or an update may break it. Then nothing is done to get around that. For the first try, a second account is the calmer choice.
- Asked about the unmodified Mac app on Linux, a Roblox employee [wrote in December 2026](https://devforum.roblox.com/t/5027773/35) that compatibility layers do not break the terms as long as they don't change the app, don't pass on its files and don't enable forbidden behaviour. yx keeps to that.
- **Your login stays on your PC**, in `~/.local/share/yx`. It is not encrypted there, so treat that folder like a password.

## What does not work

- Voice chat has not been tested.
- There is no built-in browser. Pages such as the one for private servers open in your own browser, and Join there goes on in the Roblox that is already open.
- Cameras, contacts and photos are reported as not there.
- X11 desktops and 32-bit systems.

## Commands

| Command | What it does |
|---|---|
| `yx` | opens the launcher |
| `yx play [link]` | starts Roblox, after an update if there is one |
| `yx update` | only updates Roblox |
| `yx setup` | puts yx into your menu |
| `yx check` | says what your PC lacks |
| `yx program.app` or `program.exe` | runs another Mac (Intel) or 64-bit Windows program. Many don't work yet |

## Update and remove

To update yx, run the install line again, or on NixOS `nix profile upgrade yx`. Roblox is kept up to date by the launcher.

To remove yx, turn off "Open Play links from the website" in the launcher first, then:

```sh
rm ~/.local/bin/yx ~/.local/share/applications/yx.desktop ~/.local/share/icons/hicolor/256x256/apps/yx.png
rm -r ~/.local/share/yx ~/.config/yx
```

The second line also deletes Roblox, its settings and your login.

## Working on it

[docs/source.md](docs/source.md) says what each file does, [docs/mac.md](docs/mac.md) how the Mac side fits together and how to test it, and [docs/mac-net.md](docs/mac-net.md) where logins are kept.

## License

[MIT](LICENSE): you may use, change and share yx, as long as the license text stays with it. Roblox is not part of yx and has its own terms.
