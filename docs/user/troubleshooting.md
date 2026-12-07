# When something looks wrong

## Torn text, flicker or blank panes

dlli draws its windows on the graphics card. A few drivers, mostly on
older Intel graphics, now and then draw a frame with pieces of another
frame in it. Text comes out torn or doubled, long coloured triangles
appear, or panes go blank, and it often gets worse once the Call window
is open.

Choose a different renderer under File › Settings › Renderer:

| Choice | Draws with |
|---|---|
| Auto | DirectX 12, or else Vulkan, OpenGL, then the CPU |
| DX12 | DirectX 12 |
| VK | Vulkan |
| GL | OpenGL |
| CPU | DirectX 12 on the processor: slow, but it always works |

The new renderer is used the next time dlli starts. Try DX12 first, then
GL. If one can't start on your machine, dlli moves on to the next and
says so in the Log. Help › System info shows which renderer is in use. The
same choice is the `renderer` line in `dlli.toml`, beside dlli.exe, if
dlli's window is too broken to use.

## Sending a report

Help › System info collects what a developer needs to see what went wrong:

- dlli's version and build
- the renderer in use and every graphics adapter with its driver
- Windows, the processor and memory
- each monitor's size and scale
- your settings (recent files are counted, not listed)
- the Log
- what the graphics libraries reported
- the last crash, if there was one

Read it, then Copy it or Save it to a file and send it with a description
of what happened. A screen recording helps too.

If dlli won't open at all, run `dlli.exe --system-info` from a command
prompt in dlli's folder. It writes the same report, without a window, to
`dlli-system-info.txt`. Pass another file name after the flag to write
there instead.

When dlli crashes it writes `crash.txt` beside dlli.exe. The next report
includes it.
