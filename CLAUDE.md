# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

This file is only for instructions to agents. Building, testing and
conventions are in [CONTRIBUTING.md](CONTRIBUTING.md); read it before
changing code. Architecture is in [docs/dev/](docs/dev/).

## Docs

- Keep this file free of technical documentation. Put anything for
  developers in `docs/dev/` and anything for users in `docs/user/`. Put
  rules for every contributor in `CONTRIBUTING.md`.
- When a change makes a doc wrong, fix the doc in the same commit.

## Commits

- Commit each change once it's verified (fmt, clippy, tests, and a look in
  the app for UI changes). Don't ask first. Never push unless asked.
- Write the message the way a person would: one short line,
  `Area: what changed`, such as `Editor: autosave`. No paragraph bodies,
  and no `Co-Authored-By`, "Generated with" or other AI attribution lines.

## Shell

- Before cargo, clear `NoDefaultCurrentDirectoryInExePath` in that same
  command (`Remove-Item Env:NoDefaultCurrentDirectoryInExePath;`).
  Otherwise the vendored LuaJIT build fails with "'minilua' is not
  recognized".
- Stop a running dlli before building (`Get-Process dlli | Stop-Process -Force`).
  It locks the exe.
- A missing test file makes the test return early and pass. When you add
  a test that reads outside files, say whether it actually ran.

## The UI thread

- Never block the main (UI) thread. Anything that can take longer than a
  frame goes on a thread, with a progress bar or spinner: parsing,
  highlighting or laying out a whole file, reading big files, PDBs,
  metadata, the network. Check big inputs too (a header dlli wrote can be
  thousands of lines), and time debug builds, not just release.

## Decisions not to undo

Some places where dlli differs from `TUI/README.md` were asked for
deliberately (see the UI section of `docs/dev/architecture.md`). Don't
"fix" ligatures back to off, and don't replace the native hit-testing in
`src/win.rs` with fake title-bar behaviour.
