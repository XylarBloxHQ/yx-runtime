# Changes

## 0.1.4 (XylarBloxHQ experimental integration)

- XylarBlox runtime capability handshake and dedicated release endpoints.
- Process-local clipboard and microphone blocking options.
- X11 and Wayland portal-parent support, pointer-lock focus handling, optional OpenGL synchronization and video-memory budget cap.
- XDG emulated-home handling and private-write concurrency fix.
- Experimental: these changes require build and runtime testing before publication.

## 0.1.3 (31 December 2026)

**New**

- **VR, on a big screen.** Choose "Play in: VR" in the launcher, and the game stands in front of you on a screen 3.2 metres wide. The headset's controllers work like a gamepad, with vibration. It needs VR software that speaks OpenXR, such as SteamVR, Monado or WiVRn. Roblox's Mac app has no VR of its own, so you do not stand inside the world. So far tested with simulated headsets only.
- **ARM.** yx runs on 64-bit ARM Linux, with the version of Roblox made for Apple's own chips, so nothing has to be translated. It needs a processor of the kind Cortex-A55, Cortex-A76, Snapdragon X or Apple M1, or newer.
- **FreeBSD** 14 and 15, through FreeBSD's own support for Linux programs.
- **Macs.** There, yx is a launcher for Roblox's own app: the modes, the frame limit, your last game and Play links.
- **An install line for each of them,** see the [README](https://github.com/XylarBloxHQ/yx-runtime#install).
- **You choose what yx opens:** the launcher, Roblox, or both. With both, the launcher stays open beside Roblox. A right-click on yx in your menu always offers the launcher, and so does `yx launcher`.
- **Back to your last game** with one click. yx reads which one it was from Roblox's own log on your PC.
- **yx updates itself.** It takes the newest version from GitHub, checks it, and starts it the next time. Packages and builds of your own stay as they are; there yx only says that a new version is out.
- **The frame limit is 9999** instead of 1000, and a click on the limit goes through 60, 90, 120, 144, 165, 240 and 360.
- `yx report` prints what helps to find a problem, without names, addresses and links.

**Older systems**

- **Systems with glibc older than 2.38,** such as Debian 12, Ubuntu 22.04 and Rocky 9: Roblox crashed at the start there, although yx itself ran. It now starts.
- **Older graphics drivers.** Metal, the fast way, now needs Vulkan 1.3 instead of 1.4, so NVIDIA 550 and Mesa 24.0 are enough.
- **Older Linux kernels.** yx needed Linux 5.11 (from 2021). Now it does without everything that came after 5.0 (from 2019).

**Lighter**

- **Roblox's downloaded game files no longer fill your memory.** Roblox keeps them in the folder for temporary files, and yx had answered `/tmp`, which Arch, Fedora and many others hold in RAM. On the test PC that was half a gigabyte after two days, and it was gone after every restart. Now they lie on the disk, in `~/.local/share/yx/tmp`, as on a Mac.
- In Roblox's menus, yx draws twice as many pictures as your screen can show, and no more. Without that, the new frame limit would let the start page run at 3800 pictures a second and keep 1.8 processor cores busy; now it takes 0.3. In a game nothing is held back.
- With Max FPS, yx asks Linux for large memory pages. Starting Roblox takes 10 to 12 percent less processor time that way, and about 90 MB more memory.

**Fixed**

- "End process" in a system monitor did nothing, because Roblox ignores that signal. yx now asks it to quit, which takes less than half a second.
- With OpenGL on X11, the picture sometimes stayed black after the window was hidden.
- On an X11 desktop with a graphics driver that was made without X11, yx says so instead of crashing.
- When the disk is full, the launcher says so in plain words.
- The numbers yx writes after a game no longer count menus and the time its window was hidden.

## 0.1.2 (31 December 2026)

**New**

- **Quality, Balanced or Max FPS.** One click in the launcher. yx reads your graphics card, processor and memory and picks the settings for them. With Max FPS, a second bar asks whether you want to keep seeing far or scale the view down too. A second click on the same button goes back to your own settings.
- **X11 desktops.** yx no longer needs Wayland.
- **Roblox stays up to date by itself** while the launcher is open. If a new version does not start, yx goes back to the last one that did.
- **Near servers.** Set "Servers" to "Near", and yx asks for a closer server when Roblox picks one that is far away.
- **The installer helps itself.** It now also knows openSUSE, Rocky and AlmaLinux. When your system has no package for a library, yx fetches a ready-made one for itself, and where the ready-made yx does not start, the installer builds it from source.
- **Older systems.** yx needs glibc 2.28 (from 2018) instead of 2.35 (from 2022).
- A logo of its own for the menus of KDE, GNOME and the rest: the blocks.

**Fixed**

- Private servers: a click on them in a game's page left Roblox stuck or opened the browser. The list now opens inside Roblox, with Join and everything else that belongs to it.
- New users were held at 60 fps, although the launcher said "Unlimited".
- Emoji in names were empty boxes.
- yx crashed at the start on a system without keyboard layout files.
- On systems with few fonts, Debian for example, the launcher took a typewriter font and its text ran out of the window.

**Lighter**

- Less memory while Roblox runs: 547 MB instead of 586 MB on the sign-in page (the middle of 3 starts each, on a PC with an NVIDIA card). Drivers of graphics cards that are not in the PC are no longer loaded, and memory that is only needed while Roblox loads goes back to the system.

## 0.1.1 (30 December 2026)

- Roblox can be started again right after it was closed.

## 0.1.0 (30 December 2026)

- The first version.
