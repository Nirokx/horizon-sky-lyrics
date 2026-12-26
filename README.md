# Sky Lyrics

Sky Lyrics is a client mod for [Horizon](https://playhorizon.dev) that floats
the words of the song you are playing in the sky. Hills, trees and clouds pass
in front of them. Written from scratch in Rust for Windows and Linux.

This version targets
[Horizon Nightly 2026-12-25](https://github.com/horizon-rust/horizon/commit/0342a42bd8279d6d5ba4b06ef6f3271b797f5667)
for Minecraft 26.4.1.

## Install

1. Install Sky Lyrics from the Horizon launcher's **Mods** page, or download
   `sky_lyrics.hmod` from [Releases](https://github.com/Nirokx/horizon-sky-lyrics/releases)
   and import it there. Use one copy of `sky_lyrics` per instance.
2. Review the native code prompt and build the enabled mods.
3. Play a track and enter the Overworld. Press **K** for a preview and
   check the Music tab to see which player was detected.

On **Windows 10 (1809 or later) and Windows 11**, use a player that appears in
[Windows media controls](https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssessionmanager).
The mod reads those sessions directly. No helper program is required.

On **Linux**, install [playerctl](https://github.com/altdesktop/playerctl)
from your distribution and use a player that reports to MPRIS. Run
`playerctl -a metadata` to check that your player is visible.

## Controls

- **K** opens the settings. The world stays visible and every change shows live.
- **J** shows or hides the lyrics.
- Both keys can be rebound in Options > Controls.

## What it runs, sends, reads and writes

- **Playback.** While lyrics or settings are visible in a world, the mod polls
  Windows media sessions or runs `playerctl` on Linux about once a second.
  It reads player names, playback status, artist, title, album, length and
  position. On Windows it also uses the playback rate and last timeline update
  to estimate the current position. It never sends playback commands.
- **Online lookup is on by default.** When the mod has no lyrics for a song yet, it
  sends that song's **artist, title, album and length** to
  [lrclib.net](https://lrclib.net) over HTTPS. The service also sees your IP
  address. To use only local files and cached lyrics, turn off **Look up lyrics
  online** in **Options → Mods → Sky Lyrics** or **K → Music**. To disable
  lookups before first play, set `online = false` in `config/sky_lyrics.cfg`.
- **It reads** its settings, your lyric files and your fonts. On Windows it scans
  `%SystemRoot%\Fonts` and `%LOCALAPPDATA%\Microsoft\Windows\Fonts`. On Linux it scans
  `/usr/share/fonts`, `/usr/local/share/fonts`, `~/.local/share/fonts` and `~/.fonts`.
- **It writes** its settings to `config/sky_lyrics.cfg`, the lyrics it found to
  `config/sky_lyrics/cache`, and makes the folders `config/sky_lyrics/lyrics` and
  `config/sky_lyrics/fonts` for your own files.

## Where the lyrics come from

If several players are open, the mod follows an active one and prefers Spotify
among active players. Pin a player in the Music tab to follow only that app.
Some apps show a title in desktop controls but omit or rarely update the
timeline. Accurate lyric sync depends on the position reported by the player.

Lyrics are looked for in this order:

1. Your own files: `config/sky_lyrics/lyrics/Artist - Title.lrc` or `Title.lrc`.
   Word tags (`<00:12.30>`) are used when present.
2. The lyrics found before, in `config/sky_lyrics/cache`.
3. lrclib.net, unless the online lookup is off.

LRCLIB times lines, not words, so word by word timing is estimated from each
word's length unless the `.lrc` has word tags. If the words run early or late, a
browser may be reporting its position badly: adjust **Timing offset**.

## Fonts

**Text > Font** lists the fonts on the system that can write text, searchable by
typing. Put your own `.ttf` or `.otf` files in `config/sky_lyrics/fonts` and they
appear first the next time the game starts. Letters the chosen font lacks come from
installed fallback fonts such as Noto, DejaVu or Segoe UI.

Text is laid out left to right with kerning but no shaping, so scripts that need
joined letters (Arabic, for one) will not join.

## Settings

Everything is on the K screen and in `config/sky_lyrics.cfg`. Options > Mods has
the two main switches.

| Tab | What it changes |
| --- | --- |
| Place | Anchor (`follow`, `compass`, `locked`), height, left/right, follow speed and dead zone, facing, curve, tilt, lean, float |
| Text | Font, size, weight, slant, letter/word spacing, line height, wrap width, alignment, case |
| Colour | Sky-matching, solid, gradient or rainbow; sung word colour; opacity; outline; glow; shadow |
| Motion | Reveal by word, letter, line or karaoke; entrance and exit style and time; word pop; wave; surrounding lines; gap hiding; song title card |
| Music | Player, timing offset, online lookup, paused behaviour, lyrics with no timing, a line on the HUD |
| Styles | Ready-made looks to start from |

Version 2.1 keeps the settings, lyrics and font folders used by versions 1 and 2.

## Limits

- The words show under an Overworld sky. They are not drawn in the Nether or the
  End, under Blindness or Darkness, or with your head in lava or powder snow. The
  HUD line on the Music tab keeps working in all of those.
- With a shader pack that draws its own sky, the words are drawn over the pack's
  picture where the terrain leaves the sky free, so its clouds don't cover them.
- Very old graphics drivers that can't read buffers in a fragment shader can't draw
  the words. The chat says so.

## Multiplayer

Sky Lyrics only draws on your own screen. It sends nothing to the server and
changes nothing about how you play. Some servers may still disallow client mods:
check the server's rules first.

## Build

Use Rust 1.99.1 and [cargo-horizon-mod from the pinned Horizon build](https://github.com/horizon-rust/horizon/tree/0342a42bd8279d6d5ba4b06ef6f3271b797f5667/crates/cargo-horizon-mod).
For a direct native build on Windows, select the `x86_64-pc-windows-gnu` host
toolchain to match the [published SDK](https://dl.playhorizon.dev/sdk-0342a42bd8279d6d5ba4b06ef6f3271b797f5667/sdk.json).
Put MinGW-w64's `bin` directory on your PATH for `dlltool` and `as`. Prefer
an install path without spaces for MinGW. The Horizon launcher manages its
own toolchain when you install the mod through the Mods page.

```sh
cargo horizon-mod build
cargo horizon-mod fits target/horizon-mod/sky_lyrics.hmod
cargo horizon-mod check --uses
cargo test -p sky-lyrics-engine
```

The build fetches the SDK and creates `target/horizon-mod/sky_lyrics.hmod`.
Run checks and tests in a disposable copy if you are packaging the mod.
Cargo adds SDK entries to the root lockfile, but the launcher expects the
registry-only `Cargo.lock` tracked here. When changing registry dependencies,
run `horizon-launcher native-lock . --update-lock` and check shared versions
against the SDK.

- `src/engine`: settings, LRC timing, player and lookup, glyph atlas, layout and
  animation, the settings screen. No game types, and the tests.
- `src/state.rs`: what the hooks share, and each frame's letters.
- `src/lib.rs`: the hooks. The mod uses only Horizon's mod API.
- `assets/sky_lyrics/shaders/pipeline/letters.wgsl`: draws the letters.

## Check playback

For a local test, disable **Look up lyrics online** and place a timed file
named `Artist - Title.lrc` in `config/sky_lyrics/lyrics` using the metadata
shown in **K → Music**. Start that track. The status should read **Lyrics
synced**. Seek across a line change and check that the sky follows. **J**
should hide the lyrics and bring them back without restarting the track.

## Licence

MIT
