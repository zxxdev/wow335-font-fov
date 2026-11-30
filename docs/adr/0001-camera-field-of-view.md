# 1. Camera field of view: two pointer reads and one write at Present

Date: 2026-11-30. Status: accepted.

## Context

Players widen the 3.3.5a camera with patched `Wow.exe` builds, or with
tools such as Transmorpher and TweakWoW2 that write the camera's field of
view. This fork adds that to the proxy, so one `d3d9.dll` gives both the
text and the camera. The proxy so far wrote nothing into the client's
memory but vtable pointers of Direct3D objects, and read the client only
through `ReadProcessMemory`; whatever is added should stay as close to
that as it can, and must do nothing on a client it was not made for.

In the 12340 client, `GetActiveCamera` (`0x4f5960`) is
`mov eax,[0xb7436c]; test eax,eax; je; mov eax,[eax+0x7e20]; ret`, and the
camera keeps its field of view in radians at `+0x40` (its getter at
`0x5fee70` loads that float; `0x5ff500` adds an offset at `+0x138` and
limits the sum to 3.124 rad). Checked by disassembling the client.

## Options

1. **Call `GetActiveCamera`** from the proxy and write `+0x40`, as
   Transmorpher does, from a timer of its own.
2. **Detour the camera's constructor** or the code that sets the value,
   and put ours there.
3. **Read the two pointers ourselves** (`[0xb7436c]`, then `+0x7e20`)
   through `ReadProcessMemory`, and write the float through
   `WriteProcessMemory`, once a frame from the `Present` hook the proxy
   already owns, after checking that `GetActiveCamera`'s 19 bytes are
   build 12340's.

## Decision

Option 3, with the setting in the existing ini (`fov`, degrees, 0 = off).

## Consequences

- Nothing of the client's runs and no code is patched; an unmapped
  address is an error from the kernel, not a crash. A wrong but mapped
  one would be written all the same: what guards against it is the check
  of `GetActiveCamera`'s bytes, which turns the feature off on any other
  client or on one patched there, and that the value read must be one
  the client could draw with (0 to 3.124 rad).
- The proxy now writes into the client's memory: one float, only while
  `fov` is not 0. The README says so where it talks about bans.
- The write lands after the frame is drawn, so a change shows one frame
  later. Writing only when the value differs keeps it to one write per
  change, per camera.
- What decides what to write (`src/fov.rs`) has no Win32 in it, so the
  host's tests cover the cases: off from the start (not even a read), a
  change, the client's value given back, a value put there by another
  tool, a new camera after a loading screen, with the client's value or
  with ours copied over. A write that fails is undone in the state, so
  the next frame asks for it again.
- With another tool setting the same value, the two would fight frame
  by frame; the README says to use one. A client that resets the field
  of view every frame would make the proxy write every frame; the log
  counts the writes (a line at 2, 4, 8, ...), so that would show.
