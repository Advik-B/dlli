# Contributing to dlli

dlli is a Windows PE/DLL inspector written in Rust with egui. It can also call
a DLL's exports and run Lua scripts against them. Read
[docs/dev/architecture.md](docs/dev/architecture.md) for how the parts fit
together.

## Setup

- Windows with the MSVC build tools. The vendored LuaJIT build runs
  `cl` and `link`.
- Rust (edition 2024) and the 32-bit target:
  `rustup target add i686-pc-windows-msvc`.
- 7-Zip, only for `build-helpers.ps1 -Dist`.

## Building

```powershell
cargo build                     # x64 debug: target\debug\dlli.exe
.\build-helpers.ps1             # x64 and x86 release builds, each beside the other
.\build-helpers.ps1 -Debug      # the same, debug profile
.\build-helpers.ps1 -Dist       # release, then dist\dlli\ and dist\dlli.7z
```

The first build downloads two NuGet packages into `OUT_DIR`: Windows' API
metadata and Microsoft's docs for it. Without the network, set `DLLI_WINMD`
to a `Windows.Win32.winmd` and `DLLI_WIN32DOCS` to the Win32Docs `.nupkg`
(or its `apidocs.msgpack`). Without either, the build warns and dlli goes
without them until Settings downloads them.

dlli is two executables. `dlli.exe` (x64) calls 32-bit modules through
`dlli-x86.exe` beside it, and the other way round. Use `build-helpers.ps1`
when you need calls or scripts to work in both bitnesses.

Two build failures have nothing to do with your change:

- **"'minilua' is not recognized" while LuaJIT builds:** the environment
  variable `NoDefaultCurrentDirectoryInExePath` is set. Clear it with
  `Remove-Item Env:NoDefaultCurrentDirectoryInExePath` in PowerShell, or run
  cargo through `env -u NoDefaultCurrentDirectoryInExePath` in bash.
  `build-helpers.ps1` clears it for you.
- **The exe is locked:** a running dlli holds it. Close dlli first.

## Checks

Run these before every commit:

```powershell
cargo fmt
cargo clippy --all-targets
cargo test
```

To run one test, or the tests of one module:

```powershell
cargo test an_x86_chpe_file
cargo test pe::hybrid
```

Most tests read real Windows files such as `System32\kernel32.dll` or the
Windows SDK's `Redist`. A test whose file isn't there returns early and
passes. The following tests need setup:

| What | How |
|---|---|
| `large_file_timing` | `#[ignore]`: run by hand with `-- --ignored`; it needs a Godot exe under `D:\SDK` |
| `sdl_hello` | `#[ignore]` because it opens a window: `cargo test sdl_hello -- --ignored`. It uses `examples\sdl2\SDL2.dll`, which is in Git LFS: run `git lfs pull` if the file is only a pointer |
| `sdl2_shapes`, `glfw_shapes`, `raylib_shapes`, `csfml_shapes` | Score what `sigs::infer` reads from the DLLs in `examples\<library>` against its `shapes.txt`. Need `git lfs pull` like `sdl_hello`. Run with `-- --nocapture` for the scores and misses |
| `shapes_from_a_header` | `#[ignore]`: writes `shapes.txt` lines from a header already preprocessed with `cl /EP`, named by `DLLI_SHAPES_FROM`. Give `cl` empty stand-ins for the standard headers (`/X /I <stubs>`, with `typedef char* va_list;` in `stdarg.h`), since dlli's prelude has those types |
| `windows_shapes`, `windows_shapes_x86` | Score `sigs::infer` against Windows metadata on DLLs in System32 and SysWOW64. They print the scores, so run them with `-- --nocapture` |
| `an_x86_chpe_file` | Set `DLLI_CHPE_X86` to an x86 CHPE DLL (ARM64 Windows' `SyChpe32`). [Winbindex](https://github.com/m417z/winbindex)'s ARM64 data lists them, and Microsoft's symbol server serves them |
| Runner tests | Call through the test binary. Set `DLLI_HELPER` to a real build to test the shipped `--call` path |
| Lua language server | `DLLI_LUA_LS_LOG` sets where emmylua_ls logs |

Don't commit Microsoft binaries or other third-party files as test data.
The exceptions are the zlib-licensed libraries in `examples\` (in Git
LFS): SDL 2.28.5 (`sdl2`, so the SDL example runs anywhere), GLFW 3.4
(`glfw`, the lib-vc2022 build), raylib 5.5 (`raylib`, win64_msvc16) and
CSFML 2.6.1 (`csfml`, SFML's C binding: SFML itself exports C++ names,
which dlli reads from the names, not the code). Each has `shapes.txt`
beside it: its functions' shapes, made from its own headers.

`src/pe/fuzz.rs` feeds damaged files to the parser. Tests build with overflow
checks on, so arithmetic that wraps fails there too. A damaged file must
never panic: it opens with warnings, or it fails to open and says why.

## Releasing

`.github/workflows/release.yml` makes a GitHub release from a tag. It
builds both bitnesses with `build-helpers.ps1 -Dist` and attaches
`dlli-<tag>-windows.zip` and `.7z`.

1. Set `version` in `Cargo.toml` and commit it.
2. Tag the commit `v<version>`, such as `v0.2.0`. The workflow fails if
   the tag and the version differ.
3. Push the commit, then the tag.

To run it again for a tag that already exists, delete that tag's
release, then start the workflow by hand from the Actions tab with the
tag's name.

## Conventions

- **Commit messages:** one short line, `Area: what changed`. Write it for a
  user where you can, for example `Editor: autosave` or
  `Hybrid: read x86 CHPE metadata`. Add a body only when the line can't hold
  something a reviewer needs, and then keep it to a sentence or two.
- **Crates first:** before writing a parser, renderer or algorithm yourself,
  look on crates.io. Binary size doesn't matter. The C declaration parser
  (`src/ctype/cparse.rs`) is in-house on purpose.
- **Portable:** dlli writes only beside its exe: `dlli.toml`, `decls\`,
  `scripts\` and `calls\`. Nothing goes in AppData or the registry.
- **The look:** the UI follows the TUI design system in `TUI/`. Its
  `README.md` sets the rules: everything on the 9 × 18 px cell grid,
  sentence case, and status words as well as colour.
  [docs/dev/architecture.md](docs/dev/architecture.md#ui) lists where dlli
  deliberately differs from it.
- **Docs:** docs for users go in `docs/user/`, docs for developers in
  `docs/dev/`. The user docs are built into dlli as its guide: add a new
  page to `guide::PAGES` (a test fails until you do), and link between
  pages by file name and heading (`scripts.md#declarations`). Code comments explain what a reader can't see in the code.
