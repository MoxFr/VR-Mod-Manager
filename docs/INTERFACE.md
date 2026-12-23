# The vrmods/1 format

How other programs (game launchers, VR optimisers…) read what VR Mods Assistant knows about a game. The interface is
a process boundary only: run `vrmods.exe` and read its JSON output, or read a file it wrote. Nothing is linked, so a
program of any licence can use it.

## Getting a report

| Way | Command | Output |
|---|---|---|
| One game, on stdout | `vrmods game <steam appid or name> [--dir <game folder>] --json` | one report |
| Several games, in a file | `vrmods export <appid or name>... --out <file.json> [--dir <game folder>]` | `{ "schema", "generatedUnix", "games": [report...] }` |

- `--dir` adds what is found locally: the Unreal `*-Win64-Shipping.exe` and whether a UEVR profile is installed for
  it, and R.E.A.L. VR's files and runtime setting.
- The exit code is 0 on success; errors go to stderr as `error: ...`, warnings (a source unreachable, its cached copy
  used) as `warning: ...`.
- The file is written to `<file>.part` and then renamed, so a reader never sees half a file.
- Sources are cached for 24 hours in `%LOCALAPPDATA%\VRModsAssistant\cache` (or `VRMODS_HOME\cache`).

## A report

```json
{
  "schema": "vrmods/1",
  "generatedUnix": 1796725036,
  "query": "738520",
  "found": true,
  "game": { "name": "Breathedge", "steamAppId": 738520, "engine": "unreal", "nativeVr": "none" },
  "uevr": {
    "tags": ["Works Perfectly"],
    "profiles": [
      {
        "id": "009fac02-...", "author": "...", "date": "2024-03-02T23:00:00Z", "description": "3DOF.",
        "archives": ["Breathedge-Win64-Shipping.zip"], "externalLinks": [], "likes": 7,
        "requires": { "kind": "unknown", "build": null, "orLater": false, "release": null }
      }
    ],
    "recommendedBuild": {
      "repo": "praydog/UEVR-nightly", "tag": "nightly-01143-...", "url": "https://github.com/...",
      "download": "https://github.com/.../uevr.zip", "note": "the profile names no build: latest nightly"
    },
    "shippingExe": "C:\\...\\Breathedge-Win64-Shipping.exe",
    "profileInstalled": true
  },
  "realvr": null,
  "mods": [],
  "hub": null,
  "antiCheat": [],
  "links": [ { "label": "MyUEVR", "url": "https://myuevr.pages.dev/" } ]
}
```

| Field | Meaning |
|---|---|
| `found` | the game is known to MyUEVR or PCVR Central (otherwise only links are given) |
| `game.steamAppId` | `null` when no source gives it |
| `uevr` | `null` unless MyUEVR lists the game or PCVR Central gives it a UEVR mod |
| `uevr.profiles` | newest first; `archives` are downloaded from MyUEVR by `vrmods import-uevr`, `externalLinks` must be followed by hand |
| `requires.kind` | `nightly` (`build`, `orLater`), `nightly-latest`, `release` (`release`: "1.05"), `fork` (joeyhodge/UEVR), `unknown` |
| `recommendedBuild` | for the newest profile naming a build, else the latest nightly; `tag` empty when that nightly is too old to be listed (`url` is then the releases page) |
| `shippingExe`, `profileInstalled` | only with `--dir`; the profile folder is `%APPDATA%\UnrealVRMod\<exe name without .exe>` |
| `realvr` | `null` unless PCVR Central lists R.E.A.L. VR for the game or `--dir` finds it |
| `realvr.preferredApi`, `realvr.openxr` | from `[RVR] PreferredAPI2` (2 = OpenXR); `null` without `--dir` |
| `mods` | PCVR Central's entries: `framework` (`uevr-profile`, `luke-ross`, `native-custom`, `vorpx`…), `quality`, `motionControls`, `price`, `status`, `difficulty`, `page`, `creatorPage` (where the mod is downloaded) |
| `hub` | PCVR-Mods-Installer-Hub's README for the mod: `needs`, `links`, `readme` |
| `antiCheat` | the names of the game's anti-cheats (AreWeAntiCheatYet, and with `--dir` their files in the folder); empty: none known. Warn before using a mod |
| `links` | pages to read: MyUEVR, PCVR Central, Reddit searches, MRSURVIV0R VR HUB |

New fields may be added within vrmods/1; a reader ignores what it does not know. A change of meaning or a removed
field will be vrmods/2.

## Opening a game's page in the manager

`vrmods ui [--game <steam appid or title>] [--dir <game folder>]` starts the manager (a local page on 127.0.0.1, in
the default browser). With `--game` or `--dir`, the page opens on that game's page. The game is found among the
installed games:

1. by its Steam appid, when `--game` is a number;
2. else by its folder (`--dir`, case and a final `\` ignored);
3. else by its exact title (case ignored).

If none matches, the page opens on the list of all installed games, its search box filled with the title (left empty
for an appid). The request is the same as for `vrmods game`: the appid when the caller knows it, else the title.

- The page gets the request as `?game=...&dir=...` on its address, read once: a reload shows the list.
- Each call starts its own manager, on its own port. One already running is left alone.
- The command does not return while the manager runs: a caller starts it and does not wait for it.

## Actions a program may ask for

| Command | Effect |
|---|---|
| `vrmods import-uevr <game> --dir <folder> [--profile <id>] [--dry]` | puts the MyUEVR profile into UEVR's folder; the folder already there is renamed `bak-<name>` (then `bak-<name>-2`, `-3`… never overwritten) |
| `vrmods realvr <folder> --openxr` | sets `[RVR] PreferredAPI2=2`; the first time, `RealVR.ini.avant-vrmods` keeps the file as it was; without `PreferredAPI2` nothing is changed |

Both change files outside the assistant: a program should ask its user first.
