# Sky Lyrics

A client mod for [Horizon](https://playhorizon.dev) (Minecraft 26.3) that floats
the words of the song you are playing in the sky, in real 3D: hills, trees and
clouds pass in front of them. Written from scratch in Rust.

- **K** opens the settings. The world stays visible and every change shows live.
- **J** shows or hides the lyrics.
- Both keys can be rebound in Options > Controls.

## What it runs, sends, reads and writes

- **It runs a program.** In a world, while the lyrics are on or its settings are open, it runs
  `playerctl` once a second to read which song your music player is on: the
  player's name, whether it is playing, the artist, title, album, length and
  position. No other program is run.
- **It sends the song to a website.** When it has no lyrics for a song yet, it
  sends that song's **artist, title, album and length** to
  [lrclib.net](https://lrclib.net), a free lyric database, over HTTPS. As with any
  website, lrclib.net also sees your IP address. Nothing else is sent, and to no
  one else. This is on by default: turn off **Look up lyrics online** (Options >
  Mods > Sky Lyrics, or the Music tab of the K screen) and nothing is sent at all.
- **It reads** its settings and your lyric and font files (below), and the fonts
  installed on your system: `/usr/share/fonts`, `/usr/local/share/fonts`,
  `~/.local/share/fonts` and `~/.fonts`.
- **It writes** its settings to `config/sky_lyrics.cfg`, the lyrics it found to
  `config/sky_lyrics/cache`, and makes the folders `config/sky_lyrics/lyrics` and
  `config/sky_lyrics/fonts` for your own files.

## Install

Horizon's launcher installs it from its Mods page. Or download `sky_lyrics.hmod`
from this repository's releases and add it there.

It needs [`playerctl`](https://github.com/altdesktop/playerctl) from your
distribution's packages, so in practice it is for Linux. Without it the settings
screen says so and no lyrics show.

## Where the lyrics come from

Any player that reports to the desktop's media controls through MPRIS works:
Spotify, a browser, mpv and others. If several are open the mod follows the one
playing, Spotify first. The Music tab can pin one.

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
Noto or DejaVu when installed.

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

Settings, lyrics and fonts from version 1 are kept: the files are the same.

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

```
cargo horizon-mod build
cargo test -p sky-lyrics-engine
```

The first command makes `target/horizon-mod/sky_lyrics.hmod` and fetches the SDK
the tests need too. After `cargo test`, `git checkout Cargo.lock` undoes the
entries Cargo adds for the SDK.

- `src/engine`: settings, LRC timing, player and lookup, glyph atlas, layout and
  animation, the settings screen. No game types, and the tests.
- `src/state.rs`: what the hooks share, and each frame's letters.
- `src/lib.rs`: the hooks. The mod uses only Horizon's mod API.
- `assets/sky_lyrics/shaders/pipeline/letters.wgsl`: draws the letters.

## Tested

- The unit tests, `cargo horizon-mod build` and `cargo horizon-mod check` for
  Horizon `c666da0`.
- The letters' shader, drawn off screen on an NVIDIA RTX 3070 in six of the
  ready-made styles: it matches version 1's to within 3 of 255 colour steps.
- In game on Horizon `fe2aeab` (Minecraft 26.4.1): it loads and the words show in the sky. The settings
  screen and shader packs have not been tried since the move to version 2.

## Licence

MIT
