**English** · [Español](README.es.md)

<h1 align="center">wow335-font-fov</h1>
<p align="center">Sharp vector text, a wider camera and outlined units for WoW 3.3.5a, in one <code>d3d9.dll</code>. Experimental.</p>
<p align="center">
  <a href="#install">install</a> ·
  <a href="#camera-field-of-view">field of view</a> ·
  <a href="#unit-outline">unit outline</a> ·
  <a href="#will-it-get-me-banned">bans</a> ·
  <a href="#what-is-wrong-with-it">what is wrong with it</a> ·
  <a href="docs/internals.md">internals</a> ·
  <a href="docs/design.md">design</a>
</p>
<p align="center">
  <a href="https://github.com/zxxdev/wow335-font-fov/releases/latest"><img alt="release" src="https://img.shields.io/github/v/release/zxxdev/wow335-font-fov?style=for-the-badge&labelColor=313244&color=a6e3a1"></a>
  <a href="https://github.com/zxxdev/wow335-font-fov/actions/workflows/ci.yml?query=branch%3Amain"><img alt="ci" src="https://img.shields.io/github/actions/workflow/status/zxxdev/wow335-font-fov/ci.yml?branch=main&style=for-the-badge&labelColor=313244&label=ci"></a>
  <img alt="client 3.3.5a (12340)" src="https://img.shields.io/badge/client-3.3.5a%20(12340)-fab387?style=for-the-badge&labelColor=313244">
  <img alt="status experimental" src="https://img.shields.io/badge/status-experimental-f38ba8?style=for-the-badge&labelColor=313244">
  <img alt="license GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-b4befe?style=for-the-badge&labelColor=313244">
</p>

> **Based on [wow-font-d3d9](https://github.com/mightsleep/wow-font-d3d9)
> by mightsleep**, whose history this repository carries unchanged. It
> adds two things, both set from the same ini and both off unless asked
> for: the camera's field of view ([below](#camera-field-of-view)) and
> an outline around units, after retail's Outline Mode
> ([below](#unit-outline)). Everything about the text is mightsleep's
> work; where this README says "I", it quotes them.

A proxy `d3d9.dll` for the World of Warcraft 3.3.5a client (build 12340).
The client rasterises each glyph once into a small bitmap and draws text
from that, so text the UI or an addon scales up goes soft. The proxy
keeps each glyph's outline in textures of its own and swaps in a pixel
shader that works out how much of every pixel the outline covers. Edges
and corners stay sharp at any scale. The client still picks the fonts,
sizes, colours and layout; only how the letters are filled changes.

<p align="center">
  <img alt="Three lines of text, each as the client draws it and as the proxy does" src="docs/compare.png" width="896">
</p>

The client's 32 px glyphs stretched to between two and three and a half
times their size, as a big nameplate or WeakAuras text is, and the same
frame with the proxy on. Screen pixels, not enlarged. Text drawn 1:1
looks the same either way.

So this is a font rasteriser living inside a Direct3D 9 pixel shader, in
a client from 2010, written by one person. It is a first version and
behaves like one. I play with it daily all the same.

## Where it has run

- A local AzerothCore in a podman container, and Warmane, where I play
  with it daily: Linux, Wine 11.19, DXVK 3.1.1, an RTX 5060 laptop.
- Windows 10 with an AMD RX 480 (driver 31.0.21921.1000). One card is
  the whole Windows test matrix. CI adds Windows Server 2022 and 2025
  without a GPU, where the DLL has to load and Direct3D has to take the
  shader; nobody looks at a pixel there.
- The unit outline, on one machine only: Windows 11, an RTX 3070, DXVK
  3.2.0 loaded below the proxy as `d3d9_real.dll`.
- Nowhere else. The MSVC build is untested, and any client build other
  than 12340 is unsupported: the proxy reads the client's structures at
  fixed offsets.

## Will it get me banned

I play with it on Warmane daily and have not been banned (yet), which
is a sample of one. I see no reason why it should happen:

- It patches no code, in Wow.exe, in the real `d3d9.dll` or anywhere,
  unless you set `portrait_size` (see [below](#unit-portraits)). It
  forwards every call and hooks Direct3D objects by pointing them at a
  patched copy of their vtable. Nothing outside Direct3D 9 is hooked,
  unless you ask for the cursor fix below, which puts a window
  procedure in front of the client's.
- It reads the client's font tables through `ReadProcessMemory` on its
  own process and writes nothing into the client's memory but those
  vtable pointers, and, only while `fov` in the ini is not 0, one float:
  the camera's field of view (see [below](#camera-field-of-view)).
- It opens no sockets, and writes files only next to Wow.exe (a log, a
  cache, see below) and in its `Logs` folder (the log, when that folder
  is there).

The unit outline goes further, and only if `unit_outline` is not 0 when
the game starts (with 0, none of it is even hooked): it walks the
client's object list, reads your quest log, and calls four of the
client's own functions from the game's thread (see
[below](#unit-outline)). It still patches no code and writes nothing
into the client's memory, and it draws nothing through walls (unless
the graphics driver lacks the INTZ format, see below); but
reading and calling the client like that is what bots do too, so if you
worry about your server's anti-cheat, leave it at 0.

What it cannot hide is that it is a DLL in the game folder, so it shows
in the process's module list. Private servers run anti-cheat (Warden)
that may look at that list, and whether a server minds a font renderer
is the server's call. Your account, your risk. `WOW_FONT_D3D9=0` makes
it forward calls and do nothing else.

## Install

1. Download `d3d9.dll` from the
   [latest release](https://github.com/zxxdev/wow335-font-fov/releases/latest).
2. Copy it next to `Wow.exe`.
3. Start the game. A `wow-font-d3d9.log` says the proxy loaded. It goes
   in the `Logs` folder next to `Wow.exe`, where the client keeps its own
   logs, or next to `Wow.exe` if there is no such folder (none is
   created); one left next to `Wow.exe` by an earlier version moves into
   `Logs` the first time. Runs append to it; past 2 MiB it starts again
   and the old one is kept as `wow-font-d3d9.log.old`.

The proxy loads the real `d3d9.dll` from the system directory. If you
already have a `d3d9.dll` in the game folder (DXVK, ReShade), rename it
to `d3d9_real.dll` before you copy the proxy in: a file of that name
next to `Wow.exe` is the one the proxy loads, however the game is
started. `WOW_FONT_D3D9_REAL` names another file, if you need one.

The log says which one it took and whether it is DXVK. If the file
turns out to be the proxy itself (the wrong one renamed), it is left
alone and the system's is used.

Under Wine, tell it to take the DLL from the game folder:

    WINEDLLOVERRIDES="d3d9=n,b" wine Wow.exe

(in Lutris: Runner options, DLL overrides, `d3d9` = `n,b`). The real
`d3d9.dll` is then the prefix's: wined3d, or DXVK if it is installed
there.

To remove it, delete `d3d9.dll`. The proxy's other files,
`wow-font-d3d9.log`, `wow-font-d3d9.ini` and `Cache\wow-font-d3d9\`, can
go too.

## Settings

`wow-font-d3d9.ini` next to `Wow.exe`, one `key = number` a line, `#`
comments. It is read again whenever it changes, with the game running,
so `v2 = 0` and back compares the proxy's text with the client's in
place.

| key       | default | meaning |
|-----------|---------|---------|
| `gamma`   | 1.5     | alpha = coverage^(1/gamma) for white text, 1 - (1 - coverage)^(1/gamma) for black (shadows, outlines), between by the colour's luma |
| `outline` | 0.25    | pixels added to the client's outline radius |
| `v2`      | 1       | 0: the client's bitmaps for every font, as without the proxy |
| `words`   | 1       | 0: magnified text reads the bands, not the texel words; 2: the words' path in colour |
| `fov`     | 0       | the camera's field of view in degrees, 20 to 175; 0 leaves the client's own ([below](#camera-field-of-view)) |
| `unit_outline` | 0  | 0 off; 1 quest objectives; 2 those and the unit under the mouse; 3 those and the target too ([below](#unit-outline)). Read when the game starts: from 0 to on takes a restart |
| `portrait_size` | 0 | unit portraits' side in texels: 128, 256 or 512 instead of the client's 64; changes four or five places of the client's code ([below](#unit-portraits)). Read when the game starts: a change takes a restart |

Environment variables:

| variable               | meaning |
|------------------------|---------|
| `WOW_FONT_D3D9`        | `0`: forward only |
| `WOW_FONT_D3D9_REAL`   | path of the real `d3d9.dll`, instead of `d3d9_real.dll` or the system's |
| `WOW_FONT_D3D9_FONTS`  | one more folder to look for font files in |
| `WOW_FONT_D3D9_TRACE`  | `1`: CPU and GPU times to the log every 5 s |
| `WOW_FONT_D3D9_CURSOR` | `1`: under Wine, stop the hardware cursor blinking while the mouse moves |

## Camera field of view

`fov = 110` in `wow-font-d3d9.ini` widens the camera to 110 degrees; any
value from 20 to 175 works, and the camera follows a change at once,
with the game running. `fov = 0`, or no line, gives the client's own
back and leaves the camera alone from then on.

What it does, at each frame: it reads the camera's address the way the
client's own `GetActiveCamera` does (the world frame's pointer at
`0xb7436c`, its camera at `+0x7e20`) and, if the camera's field of view
(`+0x40`, in radians) is not the one asked for, writes it. A camera the
client makes anew, after a loading screen, gets it again. Before any of
that it compares `GetActiveCamera`'s code with build 12340's: on any
other client the setting does nothing and the log says so. Each time
the value is first written into a camera, and when the client's own is
given back, the log says what the client's own value was.

Unlike the text, this writes into the client's memory. Other tools write
the same value; still, if your server's anti-cheat minds memory writes,
leave `fov = 0`. Do not set it here and in another tool
(Transmorpher, TweakWoW2) at the same time: each would put its value
back over the other's.

## Unit portraits

`portrait_size = 128` in `wow-font-d3d9.ini` has the client draw unit
portraits (what `SetPortraitTexture` draws for addons, among them) at
128x128 instead of 64x64, as the Wow.exe patches known as "HD128" do,
without a patched Wow.exe. `256` and `512` go further, for portraits
shown large or on a 4K screen; each step costs four times the memory of
the one before for every portrait the client keeps (512 is 1 MiB a
portrait). Other values leave the client's 64. It is read once, when
the game starts.

It does what those patches do, in memory: the two places that hold the
size 64 get the new one, and the two calls that pass it as arguments go
through two small functions of the proxy that pass the new size and
then jump on to the client's own. The client rounds a portrait with a
mask it has only for 64 and 128; at 256 and 512 the call that asks for
the mask goes through the proxy too, which makes the client's (square)
one round once. Before writing anything it compares all five places
with build 12340's code; on any difference, another client or a
Wow.exe that already carries such a patch, it writes nothing and the
log says where.

Icons an addon puts into a portrait (`SetPortraitToTexture`, as debuff
or class icons) stay at 64: the client makes those on a path of its
own, from icon files that are 64x64 anyway.

This is the one setting that changes the client's code, and code is
what anti-cheat looks at. If your server's anti-cheat worries you,
leave `portrait_size = 0`: then none of it is read or written. Do not
use it with a Wow.exe patched for HD portraits: the proxy leaves that
one alone, so the setting does nothing there.

## Unit outline

A thin glow around units, as retail's Outline Mode draws it since
Warlords of Draenor. `unit_outline` in `wow-font-d3d9.ini` picks what
gets one, with retail's choices:

| value | outlined |
|-------|----------|
| 0     | nothing; the outline's hooks are not even installed (the default) |
| 1     | quest objectives: living creatures a quest in your log still wants, in yellow |
| 2     | those, and the unit under the mouse (retail's default) |
| 3     | those, the unit under the mouse and your target |

<p align="center">
  <img alt="In-game screenshot of WoW 3.3.5a: two Kobold Vermin, both quest objectives, each drawn with a thin yellow outline around its model." src="docs/outline.png" width="560">
</p>

Two creatures a quest still wants, outlined in yellow, while the outline
was being written. A 1:1 crop, not scaled; the white arc is another
addon's.

The unit under the mouse and the target take the colour the client's
own target frame gives them (red, yellow, green, blue for a friendly
player not flagged for PvP, grey once tapped by someone else). They
start bright and settle over 0.9 s (mouse) or 0.32 s (target), the
fade times of retail's settings; a quest objective under the mouse stays
yellow. Of the quest objectives, the 16 nearest within 80 yards are
outlined. Walls, trees and anything else in front of the unit hide its
outline (with the INTZ depth format, which current drivers and DXVK
have; see [what is wrong with it](#what-is-wrong-with-it)).

With nothing to outline (no quest in the log, none of their creatures
around, nothing under the mouse) it costs one flag read a draw, so it can
stay on for a character that never quests. Between 1, 2 and 3 the ini
can change with the game running; to 0 and back, too, once it was on at
the start. If it was 0 when the game started, the log says to restart.

How it does it:

1. **What to outline**, four times a second and at once when the mouse
   or the target changes. It walks the client's object list, reads which
   quests are open in your log, and asks the client's own function behind
   the quest lines in its tooltips (`0x5e2370`) whether a quest wants a
   creature, once per kind until the log changes. The colours come from
   the function behind the target frame's (`0x521bf0`). The player's GUID
   (`0x4d3790`) and an object from a GUID (`0x4d4db0`) are the other two
   functions called.
2. **Which draws are a unit's.** At each indexed draw it looks up its own
   thread's stack for the frame of the client's model-batch function
   (`0x8203b0`, called from one place only), which holds the model being
   drawn. Weapons and mounts are found by their parent model.
3. **Stamp.** Such a draw is drawn once more into a mask of the proxy's
   own, at twice the screen's size, with its depth kept beside it.
4. **Compose**, once a frame, just before the interface is drawn: the
   mask is brought down to the screen, spread into a thin glow outside the
   silhouette, and drawn over the scene against the client's own depth
   buffer, so what stands in front of the unit hides it. By then
   everything is in the depth buffer; when the unit itself was drawn, it
   often was not yet.

Before any of it the code it relies on is compared with build 12340's;
on any other client the setting does nothing and the log says so. Why it
is done this way and not by patching the client: [ADR 2](docs/adr/0002-unit-outline.md).

## What is wrong with it

Known, and not fixed:

- It costs GPU time: half a millisecond of a frame at the median in my
  sessions, 0.2 to 1.3 ms most of the time (RTX 5060 laptop GPU under
  DXVK), about an eighth of the frame. Text with a shadow pays twice,
  since the client draws the shadow as the same letters again in black.
- The first time a font shows up at a size, its cells are worked out on
  the game's thread: hitches of up to some 20 ms were seen, once. After
  that they come from a cache on disk, until the next update of the DLL
  changes the encoder and the cache starts over.
- An outline's alpha is a ramp over the distance to the glyph, which is
  the true area only for a straight edge wider than a pixel. Outlined
  text drawn at half size has about one pixel in seven off by more than
  16/255. At full size and above it is under 1.2 %.
- Black text drawn exactly 1:1 takes its coverage back out of a byte
  kept for white text, and loses up to 16/255 on some edge pixels.
- Monochrome (pixel) fonts, text drawn without a vs_3_0 vertex shader
  and fonts whose file the proxy cannot find stay the client's bitmaps.
- On Windows' own Direct3D 9 the decoder (about 1450 ps_3_0
  instructions) has run on that one AMD card. If a device refuses it,
  the log says why (lines starting `diag:`) and Microsoft's
  `d3dcompiler_47` compiles it instead, about 11 s at start; if that is
  refused too, text stays the client's.
- Other mods that redraw the game's text (Lexara, TweakWoW2's HD Font,
  awesome_wotlk's MSDF mode) take the same draws. Use one at a time;
  nothing has been tried together with them.
- Under another `d3d9.dll` that loads this one as its own real DLL, two
  things go wrong. The client frees `d3d9.dll` and loads it again by
  name, and if the DLL below this one is also called `d3d9.dll` (the
  system's is), the client gets that one and skips both; a
  `d3d9_real.dll` next to `Wow.exe` avoids it. And the proxy tells a
  font by the texture pointer the client keeps: a wrapper that hands
  the client stand-ins for its textures (Northlight does) leaves every
  font unknown and the text the client's. I tried it once; the first is
  solved, the second is not.

The unit outline, known and not fixed:

- Only creatures a quest wants killed are quest objectives: the
  client's function answers for those. Objects to click in the world,
  and creatures that only drop a quest's item, get no outline.
- The outline is drawn 3 yards nearer than the unit, so that the ground
  and the grass at its feet do not cut it into specks. Something thinner
  than that standing right in front of the unit does not hide it.
- Without the INTZ depth format (a vendor format; current drivers and
  DXVK have it) it is drawn without depth, through walls, and the log
  says so once.
- The 16 nearest are told by a position at `+0x798` in each unit, which
  bots for this build read but the client's code was not seen to; it is
  used only when the player's own reads as a place in the world, and
  without it the 16 are not the nearest.
- It costs CPU time at every draw of the world while something is
  outlined. The log says how much every 30 s; it has not been measured
  with this version.

Unknown ones are likelier than not. Open an
[issue](https://github.com/zxxdev/wow335-font-fov/issues) with
`wow-font-d3d9.log` (it names the GPU and its driver, and Wine and DXVK
where they are), your OS, a screenshot, and the addons that draw the
text in question.
A screenshot with `v2 = 0` beside one with `v2 = 1` shows whether the
problem is the proxy's.

## How it does it

1. **Whose glyphs.** The client keeps every font it makes in one list.
   The proxy finds the list in the client's memory and, whenever the
   client uploads a glyph cache, reads which font it belongs to and which
   glyph sits in which cell.
2. **Outlines.** It reads the font file itself (from the game folder or
   the client's MPQ archives), cuts each glyph into monotone quadratic
   pieces on a 16-bit grid, unites contours that overlap, and stores the
   pieces one a texel in a float texture.
3. **Per texel.** Beside each of the client's glyph caches it keeps a
   byte per texel (the exact coverage at 1:1) and a word naming the few
   pieces a magnified pixel there can touch.
4. **Per pixel.** While a glyph cache is bound, the device gets the
   proxy's pixel shader in place of the client's. Text drawn 1:1 reads
   the byte. Anything else integrates the outline over the pixel's box:
   Green's theorem, one root formula without cases, two-point Gauss,
   which is exact for the cubics that come up. No sampling.
5. **Once.** The bytes, words and outlines go to a cache on disk, so a
   session after the first only reads them.

The long version, with the costs, the build and the tests, is in
[docs/internals.md](docs/internals.md). The tricks, numbered, each with
why it holds and what it bought, are in [docs/design.md](docs/design.md).

## Building

    nix build            # result/d3d9.dll
    nix flake check      # build, lints, tests, shader bytecode, the DLL's imports and exports

Releases are built from a tag and are reproducible:
`nix build github:zxxdev/wow335-font-fov/vX.Y.Z#release` gives the
same bytes as the download. Building without Nix, and the tests and the
bench, are in [docs/internals.md](docs/internals.md).

## Credits

The text renderer, its design and its documentation are
[mightsleep's wow-font-d3d9](https://github.com/mightsleep/wow-font-d3d9).
That the camera's field of view sits at `GetActiveCamera()` + `0x40` is
how [Transmorpher](https://github.com/Kirazul/Transmorpher) sets it; the
code here is written anew and was checked against the 12340 client's
own instructions (see `src/camera.rs`).

The unit outline follows retail's Outline Mode (its modes, colours and
fade times) and the approach of WarcraftXL's
[wxl-unit-outline](https://github.com/WarcraftXL-Extensions/wxl-unit-outline)
(GPL-3.0): stamp the batches of the outlined models into a mask and
spread it. Its code is not used here; wxl-unit-outline detours the
client's code, and this finds the same model from the stack instead.

The client's structure layouts follow [whoa](https://github.com/whoahq/whoa)
and [squall](https://github.com/whoahq/squall), corrected where a dump of
the client disagreed. The MPQ reader follows StormLib's and Ladislav
Zezula's descriptions of the format. Fonts are parsed by
[ttf-parser](https://github.com/harfbuzz/ttf-parser), MPQ sectors inflated
by [miniz_oxide](https://github.com/Frommi/miniz_oxide).

## License

Copyright 2026 mightsleep; the field of view and the unit outline,
copyright 2026 zxxdev.
GPL-3.0-or-later; see `LICENSE`.
