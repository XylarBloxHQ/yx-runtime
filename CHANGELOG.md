# Changes

## Next version

- On an X11 desktop with a graphics driver that was made without X11, yx says so instead of crashing.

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
