# Mac side: how it fits together

Goal: run the official, unmodified Mac Roblox app on Linux and FreeBSD, lighter and faster to start than a whole macOS environment. yx is a program of its own on both systems. An Intel or AMD computer gets the app for Intel Macs, an ARM one the app for Apple's own chips, so no instruction has to be translated. On a real Mac, yx is only the launcher, and Apple's system runs the app.

## Parts (`src/mac`)
`docs/source.md` says what each file does and what to know before changing it.

| File | What |
|---|---|
| `mod.rs` | loader: maps the program, binds names, starts it |
| `objc.rs` | Objective-C core. Read its part in `docs/source.md` first: `classes!`, `extend!`, `msg!`, `ivars`, `cfstr`, `string`, `text`, `make_block`, `call_block!` |
| `system.rs`, `posix.rs`, `dispatch.rs`, `unwind.rs` | libSystem, GCD, stack unwinding |
| `cxx.rs` | libc++, libc++abi, Objective-C exceptions |
| `foundation/` | CoreFoundation and Foundation (one object for both) |
| `appkit/`, `graphics.rs` | windows, input, CoreGraphics, CoreText, ImageIO |
| `opengl.rs`, `audio.rs`, `iokit.rs`, `media.rs`, `net.rs`, `misc.rs` | the framework in the name |
| `air/`, `vk/`, `metal/` | Metal shaders to SPIR-V, Vulkan, Metal API. `metal/tape.rs` keeps the driver off the main thread, `metal/finish.rs` and `metal/live.rs` make small pictures large and sharp. Textures are found in descriptor heaps; `metal/classic.rs` does the same with one large descriptor set for older drivers. The cache in `metal/pipeline.rs` knows finished shaders by their content, so they survive updates; changes in that file or in `device.rs` empty it |
| `air/msl.rs` | compiler for shaders that a program hands over as Metal source text. Not there: templates, switch, samplers written into the shader, macros with arguments, function constants |
| `appkit/door.rs` | a running program takes links and "show yourself" from later starts, through a socket in `$XDG_RUNTIME_DIR/yx` |
| `host/` | everything that differs between Linux and FreeBSD for a Mac program: numbers, flags, layouts. What the rest of yx needs from the system is in `src/sys` |
| `site/` | Roblox's own web pages, drawn by yx: profiles, friends, search, inventories, games, servers, communities |
| `cpu/` | everything that differs between Intel and ARM: calls, registers, exceptions, setjmp |
| `vr/` | the game on a large screen in a VR headset, and its controllers as a gamepad |
| `trace.rs` | `YX_TRACE=file` counts what the program calls |

The launcher is in `src/launcher`: `roblox.rs` (which version is current, download, check, unpack), `board.rs` (what it is doing: looking, downloading, starting), `picked.rs`, `auto.rs`, `measure.rs` and `history.rs` (the graphics for this PC), `tips.rs`, `window/`, `wall.rs` and `art.rs` (its window), `renew.rs` (updates of yx itself), `settings.rs`, `mod.rs` (commands), and `linux/` and `macos/` for what differs there: windows, menu entry, Play links, starting Roblox. When Roblox leaves its place to its own updater, the launcher waits for the new one.

Every module has `list(v)` (functions and constants by their C name, without the leading underscore) and `register()` (classes, through `classes!`). A module may become a folder. `apis_c!` in `system.rs` makes `list` for plain functions.

## Rules
1. **Own code only.** No crates, and no code from any other launcher, runtime or translator, not even as a model. Public documentation, descriptions of file formats and ABIs, and the behaviour of our own test programs are fine. System libraries may be loaded at run time (graphics driver, Wayland, X11, ALSA/PipeWire, libcurl, FreeType).
2. **The Roblox app stays as it is.** Never change its files or its code in memory, never block its telemetry, never hide or fake results to get past anti-cheat, integrity or attestation checks. Such checks get the plain truth ("not supported", "not found"). Never make up serial numbers, hardware IDs or device tokens. Report the real CPU, RAM and GPU. A macOS version number is fine: programs need it to choose functions. What only works by breaking this rule is not done. The one file yx adds is `ClientSettings/ClientAppSettings.json`, the place Roblox made for fast flags: only flags from Roblox's own list of allowed ones, only when a mode needs them, and never over a file that somebody else wrote.
3. **Light and fast.** Costs at start and per frame matter: do work when first needed, no polling, no idle threads, no needless copies.
4. **Readable without comments.** The code has none: use names and small functions that explain themselves, and put reasons into `docs/source.md`. `cargo fmt` for Rust, `clang-format` (`.clang-format`) for the C sources.
5. **Honest.** Test everything you can with your own test programs (`. tests/mac/env.sh`, then `compile_objc source.m program`; see `tests/mac/objc.m`; write needed declarations by hand, there are no Apple headers). A function that is only a placeholder must say so on stderr once when called. Never report something as working that you did not run.

## Tests
Build the test programs with `tests/mac/build.sh` (Windows ones: `tests/win/build.sh`, `tests/dx/build.sh`), then `tests/all.sh` runs everything at once in about half a minute; `cargo test --release` runs the unit tests. All of it is silent and on invisible screens, and nothing reaches your desktop, password store or browser.

| Script | What |
|---|---|
| `screen.sh command` | an invisible screen (1080p, 200 Hz; `WLR_RENDERER=gles2` or `vulkan` to try the card). `grim` inside it takes a picture, `input.py` moves the mouse and presses keys like a real device |
| `appkit.sh [appkit2]`, `gl.sh [gl] [audio] [pad]`, `glwin.sh`, `net.sh name...` | build and run the test programs for windows, OpenGL, sound, controllers, network, video and small frameworks |
| `metal.sh [metalwin, metalbench]` | the Metal tests, with Vulkan's validation (`CHECK=0` leaves it out). A second run takes the shaders from the cache, with samplers in another order and without the validation, which once hid a crash |
| `headset.sh` | VR, with a stand-in for the headset's software (`headset.c`, checked against the official OpenXR headers): which picture arrives, where the screen stands, controllers, vibration, a pause, and a headset that is suddenly gone. With `mesa` (see below) also with the headset on a second graphics card |
| `metal.sh tape` with `SECONDS_EACH=n` | presses the engine from many threads at once: parallel encoders, chains over several command buffers, events between queues, resources changed or released right after a draw, dropped command buffers, windows resized and closed while drawing, and leaving in the middle |
| `metal.sh layouts` with `YX_LAYOUTS=on` | pictures that are drawn on, read, copied and drawn on again, in every order |
| `sharp.sh` | a program that draws at the size yx tells it, like Roblox: whole, on a desktop at 125 %, at 75 % with the counter, at 50 %, and changed while it runs. The picture must reach every edge of the screen |
| `metal.sh frame` with `WIDTH HEIGHT SAMPLES FRAMES` | a frame like a game's, to look at what the driver makes of it |
| `metal.sh metalpack` with `METAL_PACK=file`, `STEP=n` | turns every n-th shader library of a file into pipelines |
| `drivers.sh [all]` | the Metal tests on Mesa's software renderer (real pictures; it lacks only pixel format 11, which exists on Apple's own chips) and on AMD's driver with a stand-in for a card (no pictures, but the driver and Vulkan's validation see every command), each with descriptor heaps and without. `all` takes more generations of cards |
| `near.sh` | near servers, with a stand-in for Roblox's log, its locations and its servers: which one is asked for, how soon, when it stops, and what is left alone (friends, parties, private servers) |
| `site.sh` | the pages yx draws itself, against made-up answers on this computer (`site.py`): clicks, back, search, requests, a check that Roblox asks for. `SHOT=folder` keeps pictures of them |
| `voice.sh` | recording: a tone from a silent sound server of its own must arrive when it is allowed, silence when it is not, and both without a new start when the question is answered in between |
| `x11.sh` | windows, mouse, keys, turning the camera and the clipboard on X11 (an invisible Xwayland). `DESK=x11` in front of `appkit.sh`, `glwin.sh`, `metal.sh`, `launcher.sh` or `drive.sh` runs those there, `FLOAT=1` with windows that keep their own size |
| `boost.sh` | the power service and GameMode, with stand-ins on a D-Bus of its own |
| `menus.sh` | the limit on pictures in menus: that it is there, that the first packets of a game server lift it, that it comes back ten seconds after the last one, and that the log's numbers leave menus out |
| `far.sh` | how far away a game server is, with a location 12 ms away and game servers 90, 25 and 95 ms away on this computer. Only the first server is worth a notification; the last one ends before it is a game |
| `pace.sh` | delay: a program that draws like Roblox, with and without `metal/pace.rs`, and whether each movement of the mouse is in the next picture. Measures time, so it runs alone |
| `sound.sh` | sound against a PipeWire of its own with silent devices; `sound.sh -- command` runs anything in there |
| `door.sh` | links to running programs, and the launcher from start to update with a stand-in for Roblox |
| `start.sh` | what yx opens (launcher, Roblox, both), the button for the last game, choices in the window, and updates of yx itself from a made-up release, once whole and once damaged |
| `busy.sh` | a program whose main thread is busy for seconds while the mouse moves fast: the desktop must not drop it, and the last movement counts. `BUSY` seconds, `SHAKE` seconds of movement with `SPEED` reports a second in groups of `BUNDLE`, `TIMES=1` shows each thread's processor time |
| `quit.sh` | programs that need a moment to end (Roblox leaves its game first), and the launcher when Roblox runs without a window, does not end, or is from an older yx |
| `keychain.sh program` | runs a program twice in a new home: without a password store, and with a new GNOME Keyring on a D-Bus of its own |
| `cxx/run.sh` | the C++ library: programs made with the real libc++ headers |
| `../old_kernel.sh` | the runtime's tests on a kernel that acts like Linux 5.0: newer calls are refused |
| `../release/install.sh` | what GitHub runs before a release: installs yx in a container of another system, opens the launcher on an X11 screen, clicks in it and closes it |
| `../release/start.sh`, `../release/mac.sh` | also there: Roblox up to its sign-in page on Linux, ARM and FreeBSD, and the app on real Macs, with a stand-in for Roblox |
| `drive.sh script`, `launcher.sh script` | run Roblox, or the launcher and what it starts, driven by a script. The app must lie outside `/tmp`, because it gets a `/tmp` of its own |

`YX=file` tests another build, `PROCESSOR=arm64` builds the test programs for ARM, `LIMIT=seconds` gives a test more time. `SHOT` keeps pictures: a folder for `quit.sh`, a file for `appkit.sh appkit`, the first part of the file names for `appkit.sh appkit2` and `metal.sh metalwin`.

**Scripts for `drive.sh` and `launcher.sh`** are shell code. `OUT=folder` is where pictures (`NAME.png`), the program's `log` and the links it `opened` go; words after the script are settings for the program (`drive.sh`: `YX_METAL=1`), arguments (`launcher.sh`).

| In a script | What |
|---|---|
| `click X Y [seconds]` | moves the mouse there, clicks and waits |
| `shot NAME [X,Y WxH]` | takes a picture |
| `say command` | input for the program, see `command` in `src/mac/appkit/event.rs`: `move X Y`, `down 1`, `up 1`, `key N`, `press N`, `release N`, `wheel X Y`, `quit` |
| `key N [seconds]` | presses a key (Linux key code) |
| `mark text`, `stats NAME` | writes a line into the log; prints processor and memory use over 3 seconds (`drive.sh`) |
| `runs`, `app` | whether the launcher runs, and Roblox's process number (`launcher.sh`) |

`drive.sh` takes `APP_HOME` and `launcher.sh` takes `LAUNCHER_HOME` as home folder; without them it is a throwaway one. Never use your own: Roblox would run with your login.

## Handy
- The app `yx play` starts gets its wishes through variables. All of them can be set by hand, for tests and for finding a problem:

**Set by the launcher**

| Variable | What |
|---|---|
| `YX_METAL=1` or `0` | 1 is Vulkan. 0 hides Metal, so that a program takes OpenGL |
| `YX_FPS=unlimited`, `screen` or a number | how many pictures a second a program is told the screen can show. Above the real rate it does not wait for the screen. A window that nobody sees gets 30 a second |
| `YX_SCALE=75`, `auto` or `auto,75` | a program draws 75 % of the window's width and height, and yx makes the picture larger (`metal/finish.rs`; with OpenGL the desktop does it, and only on Wayland). `auto` moves between 50 and 100 %, `auto,75` starts at 75 % |
| `YX_GOAL=number` | the pictures a second that `auto` aims at, 60 if nothing is said |
| `YX_COUNTER=on` | shows the counter from the start. Shift+F8 turns it on and off |
| `YX_MENUS=calm` | no more than twice the screen's rate while no game server sends anything |
| `YX_SERVERS=near` or `any` | whether yx looks for near servers |
| `YX_MICROPHONE=ask`, `yes` or `no` | whether a program may listen |
| `YX_VR=on` | the game in a VR headset |
| `YX_FULL_POWER=on` or `needed` | asks the desktop's power service and GameMode for full speed, at once or only when the game stays slower than the screen |
| `YX_LARGE_PAGES=on` | large memory pages: less processor time, 70 to 90 MB more memory |
| `YX_BATTERY=save` | 60 pictures a second while the battery runs down |
| `YX_LANGUAGE=code` | the language of yx's own texts |

**For the graphics**

| Variable | What |
|---|---|
| `YX_VK_CHECK=1` | Vulkan's validation |
| `YX_VK_SOFT=1` | allows drivers that draw in software |
| `YX_VULKAN=1.3` | acts like a driver with Vulkan 1.3 |
| `YX_HEAP=off`, `YX_BAR=off` | like a driver without descriptor heaps, like a PC without Resizable BAR |
| `YX_CARD_MEMORY=MB` | like a card with only that much memory free |
| `YX_SHARED_MEMORY=on` or `off` | like a graphics chip inside the processor, or like a card of its own |
| `YX_LAYOUTS=on` or `off` | whether pictures change their layout (`track.rs`; off only for NVIDIA) |
| `YX_TAPE=on` or `off` | whether another thread talks to the driver (`tape.rs`) |
| `YX_PACE=off` | tells a program at once when a picture is finished. Without it the news comes just in time for the next picture (`pace.rs`): the same frame rate, but one or two pictures less delay when the card is the limit |
| `YX_SYNC=on` or `off` | decides alone whether pictures wait for the screen |
| `YX_STATS=seconds` | how often the log gets its numbers, every five minutes if nothing is said: pictures a second, how even they came, whether the card or the program was the slow part, and what each step of one picture costs the card (size, `x4` samples, `2c` colours, draws, milliseconds) |
| `YX_CACHE=folder` | another place for finished shaders |

**For tests**

| Variable | What |
|---|---|
| `YX_LOG=1` | shows the program's own log |
| `YX_TRACE=file` | counts what the program calls |
| `YX_STRICT=1` | stops at a method that is not written yet, instead of answering 0 |
| `YX_DESK=x11` or `wayland` | which desktop, when both are there |
| `YX_AUDIO=device` | an ALSA device. `null` keeps quiet, `file:/path` writes the sound to a file |
| `YX_KEYCHAIN=file` | passwords go to the file and not to the desktop's store |
| `YX_HOME=folder` | the home of the program, and yx's own data in it |
| `YX_BOOST=1` | full power and large pages for any program |
| `YX_SITES=address` | asks `address/games/…` instead of `games.roblox.com/…`, and so on for each of Roblox's web services. `YX_GAMES` does it for that one only |
| `YX_INPUT=folder`, `YX_SUPPLIES=folder` | recorded controllers, made-up batteries |
| `YX_OPENXR_LOADER=library` | goes through the official OpenXR loader, which is the way to its validation layer |
| `YX_TEST_INPUT=pipe` | reads mouse and keys from a file, on a Mac `YX_TEST_EVENTS` |
| `YX_STILL=1` | keeps the launcher's picture still |
| `YX_FROM=address` | takes updates of yx from another place |
| `YX_READY_MADE=1` | while building: allows the release binary to be replaced by an explicit `yx update` |

- The test input `scale 75` changes the size of a running program's picture.
- **The pictures of the README:** `YX_PICTURES=folder cargo test --release -- --ignored pictures_for_the_readme`, then `tests/release/pictures.py folder drawing docs`. They show the version from `Cargo.toml`, so draw them after changing it. Without the drawing, `tests/release/pictures.py folder - docs` makes only those of the launcher. The drawing for the cover is not part of the source. `docs/preview.png` is what chats show for a link to the project. GitHub takes it only by hand: Settings, Social preview, Edit.
- VR takes the software that `XR_RUNTIME_JSON` or `openxr/1/active_runtime.json` in the usual folders names. Monado has a simulated headset, `SIMULATED_ENABLE=1`, that shows both eyes in a window.
- Build tools are in `~/.cache/yx-tools` and can be fetched again: `llvm-mingw` (release 20261215 of github.com/mstorsjo/llvm-mingw, ucrt-ubuntu-22.04-x86_64), `mac-std` and `win-std` (rust-std 1.99.1 for x86_64-apple-darwin and x86_64-pc-windows-gnullvm from static.rust-lang.org/dist), `sway` (a copy of the installed one, without its right to real-time priority: with a limit of zero for that, the kernel would kill it), `mesa` (for `drivers.sh`: Mesa 26.3.3 from archive.mesa3d.org, built with `-Dvulkan-drivers=amd,swrast -Dgallium-drivers=llvmpipe -Dtools=drm-shim -Dplatforms=wayland -Dopengl=false -Dglx=disabled -Degl=disabled -Dgbm=disabled`; its libraries in `lib`, the two driver files in `icd`), `openxr` (for `headset.sh`: the headers of the OpenXR SDK in `include`; `OPENXR=folder` names another place). `cargo test` finds headers in other places with `YX_HEADERS=folder`.
- Every method name the Roblox app contains: `~/.cache/yx-tools/selectors.txt`. Missing functions: `target/release/yx --check` with the app.
- Unknown methods are printed once as "is not written yet" and answer 0.
- The app's own memory manager (libmimalloc) replaces malloc and free for every image but itself; the loader honours that (`__interpose`). So memory that the program will free, or that it gave us to free, must go through `mac::malloc`, `mac::free`, `mac::realloc`, `mac::aligned`, never through libc or Rust's allocator. That includes everything libc allocates for the caller (strdup, getcwd(NULL), asprintf, getline, scandir). `mac::swapped(address)` gives the replacement of a function: dlsym must return that.
