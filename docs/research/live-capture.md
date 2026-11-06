# Live capture with a console debugger

How to log values from the running game without elevation or an injected plugin: attach the Windows SDK's 32-bit `cdb`, set breakpoints whose commands print and continue, and let the session detach itself. The shader light constants in [r5-previews.md](r5-previews.md#lighting) were captured this way. `plumb-live` ([live-debugger.md](../live-debugger.md)) will replace this for anything recurring.

## Rules

- Use a test neighbourhood only, and don't save. The game writes to the user's Documents folder as it runs, which is fine. The capture itself only reads memory.
- Attach with `-pd`, so ending the debugger detaches instead of killing the game.
- Write the log to scratch, with `.logopen` and stdout redirected to a file.

## Make every session end itself

Break-ins don't reach the debugger: `DebugBreakProcess`, Ctrl+Break and a remote client's break request all create the usual break-in thread, which exits without stopping, and the game keeps running. Presumably the game or its launcher clears the PEB debugger flag that the break-in thread checks (**Inferred**). Breakpoint events still arrive, so a session that is armed and running can only end from inside a breakpoint command.

So every script includes a watchdog: a breakpoint on a function called once per frame (`d3d9!CBaseDevice::Present` and `d3d9!CSwapChain::Present`) that counts frames and, past a limit, runs `bc *; .logclose; qd`. The capture breakpoints also count their hits, and the watchdog ends the session early once enough are logged.

```
bp d3d9!CD3DBase::SetVertexShaderConstantF_FP ".if (@$t3 < 0n24) { r $t3 = @$t3 + 1; kb 4; df poi(@esp+c) L(dwo(@esp+10)*4) }; gc"
bp d3d9!CBaseDevice::Present "r $t5 = @$t5 + 1; .if ((@$t5 > 0n90) | (@$t3 >= 0n24)) { bc *; .logclose; qd } .else { gc }"
```

`qd` from a breakpoint command runs while the target is stopped, so the debugger removes its breakpoints and resumes every thread before it detaches.

## Recovering from a session that won't end

- **Never kill `cdb` while the target is stopped.** The game's threads stay suspended after the debugger is gone. Resume them with `NtResumeProcess`, but leave alone any thread the debugger created to break in: if it runs, it reaches an `int3` with no debugger attached.
- Killing `cdb` while the target is running detaches it (because of `-pd`), but leaves its breakpoint bytes (`0xCC`) in the code. Before killing it, read the original bytes from the DLL file (`cdb -z <dll>`, `db <symbol>`). Afterwards, attach a new session with an initial command list that writes them back and ends with `qd`. The initial attach stops the target, so the whole list runs before the game continues.

## Direct3D 9 entry points

The game's device calls `CD3DBase::SetVertexShaderConstantF_FP`, not `CD3DBase::SetVertexShaderConstantF`, and never calls fixed-function `SetLight`. Public symbols for `d3d9.dll` come from the Microsoft symbol server. Arguments are stdcall (`this`, start register, data pointer, register count), so `dwo(@esp+8)` is the start register and `dwo(@esp+10)` the count.

All vertex shader constants come from one engine function that uploads a whole block starting at c0 (8, 15, 50, 236 or 256 registers) before a draw. A capture filters on block size and dumps whole blocks, and the material shader text (`bindConstants` lines in `Materials/*.matShad`) gives the register meaning.
