<p align="center"><img src="assets/icon.png" width="128" alt="VR-Mod Manager"></p>

# VR-Mod Manager

A Windows tool that shows, for every PC game you own, the VR mods the community made for it, and helps you find
more games to play in VR.

- **My games**: your installed Steam, Game Pass, Epic Games Store and GOG games, plus the games of your Steam and Epic
  libraries that are not installed when a VR mod exists for them (and games added by hand, such as an emulator with its VR
  port) with their art and the VR mods known for each: UEVR (MyUEVR's verdict and profiles, the UEVR build each profile
  asks for, one-click import of a profile into UEVR's folder), R.E.A.L. VR (whether Luke Ross's mod exists, its runtime
  setting in the game's folder), and the other VR mods listed by PCVR Central and the PCVR-Mods-Installer-Hub.
- **Sales**: every game with a known VR mod that is on sale now on Steam, GOG, the Microsoft Store (PC Game Pass games)
  or the Epic Games Store, biggest discount first. Filters by store, mod, minimum discount, and a switch that hides the
  games you already own. A click opens the game's page: its VR mods, its offer in each store, its Steam page.
- **Free games**: the games free to keep right now on Epic (and the next ones), Steam and GOG. The **Free Game
  Claimer** button opens [Free Game Claimer](https://github.com/spin311/epic-free-games-claim), a separate browser
  extension that claims them on your accounts.

Everything runs on your PC. The page is served on 127.0.0.1 only, behind a random token. Your games are read from the
stores' local files (Steam's `libraryfolders.vdf`, `appmanifest_*.acf` and library cache, the `XboxGames` folders and
each game's `MicrosoftGame.config`, the Epic launcher's install manifests and catalogue cache, the GOG installers' registry entries). Where each store is installed is read from Windows' registry: nothing is tied to one PC. Nothing about you is sent anywhere: the
stores are asked for prices by game id only.

## Screenshots

<p align="center"><img src="docs/screenshots/my-games.jpg" alt="My games: installed games and their VR mods"></p>

| A game's page: its UEVR profiles and known mods | Sales of games with a VR mod |
|---|---|
| <img src="docs/screenshots/game-sheet.jpg" alt="A game's page"> | <img src="docs/screenshots/sales.jpg" alt="Sales"> |
| **A game on sale: its offers and its VR mod** | **Free games right now** |
| <img src="docs/screenshots/sale-sheet.jpg" alt="A game on sale"> | <img src="docs/screenshots/free-games.jpg" alt="Free games"> |

## Install

Download **VR-Mod-Manager-Setup.exe** from the [latest release](https://github.com/MoxFr/VR-Mod-Manager/releases/latest)
and run it. It installs for your user only, without administrator rights, in
`%LOCALAPPDATA%\Programs\VR-Mod Manager`, with Start menu and desktop shortcuts. It is removed from Windows' Settings >
Apps like any app (its settings and cache are kept unless you choose to delete them too). `vrmods.exe` from the same
release also runs as is, without installing.

The manager is in French when Windows is in French, in English otherwise; the ⚙ settings can force either.

### Linux

Download **vr-mod-manager-linux-x86_64** from the same release: one static program (x86-64, any distribution, nothing
to install beside it). It reads the Linux Steam client's games: `~/.local/share/Steam`, the Flatpak's and the snap's
folders.

```
chmod +x vr-mod-manager-linux-x86_64
./vr-mod-manager-linux-x86_64 install     # ~/.local/bin/vr-mod-manager, the applications menu and a desktop launcher
vr-mod-manager uninstall                  # --purge also removes the settings and cache
```

What differs from Windows:

- The window is an app window of a Chromium browser found on the PC (Chrome, Brave, Edge, Chromium), else a tab of the
  default browser: no WebView2. The manager ends a few seconds after its window is closed.
- Downloads go through `curl`, archives through `bsdtar` (or `unzip`), links through `xdg-open`.
- Settings and cache are in `~/.local/share/VRModsAssistant`.
- A UEVR profile is imported into the game's own Proton prefix
  (`steamapps/compatdata/<appid>/pfx/drive_c/users/steamuser/AppData/Roaming/UnrealVRMod`), where UEVR looks for it.
- Game Pass, Epic and GOG libraries are Windows only for now (Heroic and Lutris are not read yet).

## Use

Double-click `vrmods.exe` (or its shortcut) to open the manager in its own window. The ⚙ button (top right) holds the settings; the
UEVR button holds the folders of the two UEVR builds.

**Favorites:** the star on a game's cover puts it on the Favorites page, where **Play** starts it through its store. For a
UEVR game, *Inject UEVR automatically* loads your own UEVR (the folder set with the UEVR button) in the game 15 to 50
seconds after it starts; keep the manager open until then. Only a game started from this page is injected, and never one
with a known anti-cheat. Windows only.

Command line:

```
vrmods ui [--browser]
vrmods install | uninstall [--quiet]
vrmods library
vrmods game "Star Wars Outlaws" --dir "C:\Program Files (x86)\Steam\steamapps\common\Star Wars Outlaws"
vrmods game 738520 --json
vrmods import-uevr Breathedge --dir "C:\Program Files (x86)\Steam\steamapps\common\Breathedge" --dry
vrmods realvr "C:\Program Files (x86)\Steam\steamapps\common\Star Wars Outlaws" --openxr
vrmods uevr-builds
vrmods sales [--refresh]
vrmods refresh
```

Other programs can read what the manager knows about a game through the open format described in
[docs/INTERFACE.md](docs/INTERFACE.md).

## Build

`cargo build --release` (Rust 2021, Windows or Linux). On Windows the window uses WebView2, and network and archives
go through Windows' own `curl.exe` and `tar.exe`; see Linux above for its equivalents.

What depends on the system is in `src/platform/`: the `Platform` trait (`mod.rs`) and one implementation per system
(`windows.rs`, `linux.rs`, and their installers). The rest of the program only calls `Os::...`, the implementation it
is built for; another system is one more file.

The Linux program also builds on Windows, with Rust's own linker (`.cargo/config.toml`):

```
rustup target add x86_64-unknown-linux-musl
cargo build --release --target x86_64-unknown-linux-musl
```

## Sources, and how they are used

| Source | Used for | How |
|---|---|---|
| [MyUEVR](https://myuevr.pages.dev/) | UEVR verdicts and profiles | its public API; a profile is downloaded from MyUEVR when you ask, kept in the local cache, never redistributed |
| [PCVR Central](https://pcvrcentral.com/mods) | mods per game | its public pages; it never rehosts files, nor does this tool: the creator's page is given |
| [PCVR-Mods-Installer-Hub](https://github.com/Mr-Nlce/PCVR-Mods-Installer-Hub) (MIT) | per-mod notes | its READMEs, linked |
| [praydog/UEVR](https://github.com/praydog/UEVR), [UEVR-nightly](https://github.com/praydog/UEVR-nightly) | UEVR builds | GitHub releases, linked |
| [joeyhodge/UEVR](https://github.com/joeyhodge/UEVR) | fork builds | GitHub releases, linked only |
| [AreWeAntiCheatYet](https://github.com/AreWeAntiCheatYet/AreWeAntiCheatYet) (MIT) | the games with an anti-cheat, marked ⚠ | its public list; the anti-cheat's files in an installed game's folder are looked for too |
| Steam store API | sale prices | public price lookups by app id, cached for six hours |
| GOG catalogue | sales, free games | its public catalogue API |
| Microsoft Store catalogue | PC Game Pass list and prices | its public catalogue API |
| [CheapShark](https://www.cheapshark.com/) | Epic Games Store sales | its public deals API (prices in US dollars) |
| Epic Games Store | free games | its public free-games list |

Not used: UEVRDeluxe's backend (its terms forbid use by other apps), uevr-profiles.com (private database), Reddit's
API (sign-in required).

## Licence

GPL-3.0-or-later, see [LICENSE](LICENSE). Profiles, mods, builds and Free Game Claimer belong to their authors and
keep their own terms. Free Game Claimer is not included: the manager only opens it.
