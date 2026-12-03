# 2. Unit outline: the model from the stack, depth tested at the end

Date: 2026-12-03. Status: accepted.

## Context

Retail's Outline Mode draws a thin glow around quest objectives, the
unit under the mouse and the target. WarcraftXL's wxl-unit-outline
(GPL-3.0) brings something like it to 3.3.5a by detouring the client's
model-batch function, `0x8203b0`, with MinHook, and it lets units show
through walls. This repository's proxy patches no code: it hooks
Direct3D through copied vtables and reads the client (ADR 1 added one
float written to the camera). The outline should keep to that, do
nothing on a client it was not made for, and cost nothing to someone
who leaves it off.

Three questions decide how:

1. Which of the client's draws belong to which unit.
2. How to keep walls and trees in front of a unit from showing its
   outline.
3. Which colour a unit under the mouse or targeted gets.

In build 12340, `0x8203b0` is called from one place only, `0x823a83`,
inside the loop at `0x823130` that draws an M2 model's batches. The loop
keeps its render context in `esi` and stores the model in `[esi+0x60]`
before the call; `0x8203b0` begins `push ebp; mov ebp,esp; sub esp,0x10;
push esi`. Every Direct3D draw of a batch happens beneath it. Checked by
disassembling the client.

## Options

Which draws:

1. **Detour `0x8203b0`**, as wxl-unit-outline does, and note the model
   before each batch.
2. **Find the frame on the stack** from the `DrawIndexedPrimitive` hook
   the proxy can add to its vtable copy: the return address `0x823a88`
   with a saved `ebp` above it pointing further up, the context 0x18
   bytes below, the model at its `+0x60`.

Walls in front:

1. **Depth test at the stamp**, with the client's depth buffer bound.
2. **Keep the unit's depth and test at the end**: stamp into a depth
   texture of our own (INTZ, which can be read back), and draw the ring
   once the world is done, with the client's depth buffer bound and the
   ring's depth written per pixel (`oDepth`).

Colour:

1. **The reaction** (Lua's `UnitReaction`, `0x7251c0`), mapped to
   colours by thresholds.
2. **The target frame's colour**, from the function behind Lua's
   `UnitSelectionColor` (`0x521bf0`, cdecl: GUID pointer, ARGB out, 0).

## Decision

From the stack (2); depth kept and tested at the end (2); the target
frame's colour (2).

## Why

- From the stack, no code of the client's is patched: the hooks are
  Direct3D's, as before. Measured in the game before anything was drawn:
  the context found agreed with the draw list's model every time.
- Testing at the stamp was tried in the game (with the client still
  patched, before this repository): with and without the depth test the
  same pixels passed. The client draws trees and walls after units as
  often as before, so at the stamp what will stand in front is not in
  the depth buffer yet. By the time the interface starts, it all is. The
  client's depth buffer is multisampled, which Direct3D 9 cannot sample,
  but it can still test against it if the ring writes its own depth.
- The reaction was asked the wrong way round at first (the player's to
  the unit, not the unit's to the player) and the thresholds were not
  the client's: neutral units came out red. The target frame's function
  weighs what the frame weighs, tapped units and players not flagged for
  PvP included, so the outline agrees with what the player sees there.

## Consequences

- Each indexed draw searches the stack while something is outlined: up
  to 4 KiB until a frame is found, then where it was last found, and
  failing that to twice the deepest it has been found at; the frame
  after each look for what to outline searches 4 KiB again, so a deeper
  path is not missed for good.
  With nothing to outline a draw reads one flag. With `unit_outline` at
  0 when the game starts, the two hooks are not installed at all, and
  turning it on needs a restart.
- The proxy now calls four of the client's functions, from the game's
  own thread inside its own calls: the player's GUID, an object from a
  GUID, the quest question behind tooltips (`0x5e2370`) and the
  selection colour. Their first bytes, and those of `0x8203b0` and its
  call, are compared with build 12340's before any of it runs. It writes
  nothing into the client's memory. The README says so where it talks
  about bans.
- The ring is drawn 3 yards nearer than the unit: the ground and the
  grass at its feet write depth like a wall and cut it into specks at 1
  yard (seen in the game). Thin things closer than that in front of the
  unit do not hide it.
- Without INTZ the ring is drawn without depth, through walls; the log
  says so. Every current driver and DXVK have it.
- The ring's pixel shaders are ps_2_0 bytecode written by hand
  (`src/ps.rs`): the build has no shader compiler for that model. Their
  disassembly by vkd3d-compiler was read against the comments, and
  `tests/ps.rs` walks their tokens.
- What decides what to outline and in what colour (`src/pick.rs`), and
  the stack search (`src/batch.rs`), have no Win32 in them, so the
  host's tests cover them with a faked client.
