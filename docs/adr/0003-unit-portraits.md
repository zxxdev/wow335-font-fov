# 3. Unit portraits: patch the client in memory, checked first, all or nothing

Date: 2026-12-15. Status: accepted.

## Context

The client draws a unit's portrait into a 64x64 texture. Patches of
Wow.exe known as "HD128" raise that to 128. One of them, applied to the
exe on disk, closed the game for some players: two of its pieces of code
fell outside the size the `.text` section declares, and the loader read
them as zeros.

The proxy patched no code until now (ADR 1 added one float written to
the camera; ADR 2 reads the client and calls four of its functions). A
portrait size needs the client's own code to change in five places: two
that hold the size 64, two calls that pass it as an argument, and, above
128, the call that asks for the round mask, which the client has only
for 64 and 128.

## Decision

`portrait_size` (0, 128, 256 or 512; 0 by default) is read once, when
the game starts, and does in memory what the exe patches do:

- All five places are compared with build 12340's bytes before anything
  is written. On any difference, another client or an exe that already
  carries such a patch, nothing is written and the log says where.
- The writes are all or nothing: if one fails, the earlier ones are
  undone.
- The two argument calls go through two small functions of the proxy
  that pass the new size and jump on to the client's own function.
  Above 128 the mask call goes through a third one, which has the
  client make its (square) mask and rounds it once.
- With 0 nothing is read or written.

## Alternatives

- **Patch Wow.exe on disk.** It is what closed the game, it needs one
  exe per player, and the proxy could not offer 256 or 512.
- **Hook with a detour library.** More code in the client than five
  checked writes, for no gain.
- **Leave portraits alone.** Players with a patched exe lose nothing
  and players without one cannot have HD portraits.

## Consequences

- The README no longer says the proxy patches no code: it says so unless
  `portrait_size` is set, and gives anti-cheat as the reason to leave it
  at 0. This is a risk the player takes by turning it on.
- Icons that addons put into a portrait (`SetPortraitToTexture`) go by
  another path at 64 and are not touched.
- Each step up costs four times the memory of the one before for every
  portrait the client keeps.
- Not proved in the game: the mask redirect above 128 (the tested
  client draws the portrait straight into a render target and never
  reaches it), and the undo path, which needs Win32 and has no host
  test.
