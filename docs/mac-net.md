# Mac side: where logins are kept, and what is not there

- **Passwords** (`SecItem*`): in the password store of the desktop (Secret Service, for example GNOME Keyring) if one runs, otherwise in `~/.local/share/yx/keychain/passwords` (mode 0600, not encrypted). `YX_KEYCHAIN=file` always uses the file. If the store is locked, the first save shows its password window; after a "no" nothing is saved in that run. Values are never logged.
- **Cookies**: `~/.local/share/yx/cookies/<program>` (0600, not encrypted). The Roblox login is one of them, so treat the file like a password. yx sends it by itself for one thing only: asking `games.roblox.com` for a game's private servers and those with friends in them (`mac/net/games.rs`). It is never printed.
- **Web pages**: there is no web view. yx draws the pages for people, games, servers, inventories and communities itself (`mac/site`), with the login the app has stored; it goes to Roblox's web services only. For all others: the page fails; in its place stands how to go on: sign in at roblox.com in the own browser and press Play there. That hands the login to the app through a Play link. Pages opened from the app in the browser do not have the login of the app.
- **DeviceCheck** answers "not supported". No token is ever made.
- **Not there**: cameras, contacts, photo library, Core ML, login items, video encoding, hardware video decoding (decoding uses libavcodec on the processor).
- **Tests**: `tests/mac/net.sh net1 net2 net3 misc1 media1` (local server, private D-Bus, temporary folders).
