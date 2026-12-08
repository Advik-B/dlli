# Builds dlli for x64 and x86 and puts each beside the other, so either one
# can call into modules of the other bitness:
#   target\release\dlli.exe + dlli-x86.exe
#   target\i686-pc-windows-msvc\release\dlli.exe + dlli-x64.exe
# -Debug builds the debug profile instead (what `cargo run` uses).
# -Dist then makes the download: dist\dlli\ with both builds, the settings a
# fresh copy starts with, empty decls\, scripts\ and calls\, the SDL2
# example, the licenses, and dist\dlli.7z of it all.
param([switch]$Debug, [switch]$Dist)
$ErrorActionPreference = 'Stop'
if ($Debug -and $Dist) { throw '-Dist is a release build: leave out -Debug' }
Push-Location $PSScriptRoot
try {

# LuaJIT's msvcbuild.bat runs the tools it just built from the current
# folder, which cmd refuses to do while this is set.
Remove-Item Env:NoDefaultCurrentDirectoryInExePath -ErrorAction SilentlyContinue

$kind = if ($Debug) { 'debug' } else { 'release' }
$flags = @(if (-not $Debug) { '--release' })
$x86 = 'i686-pc-windows-msvc'

if (-not (rustup target list --installed | Select-String -SimpleMatch $x86 -Quiet)) {
    rustup target add $x86
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
}

cargo build @flags
if ($LASTEXITCODE) { exit $LASTEXITCODE }
cargo build @flags --target $x86
if ($LASTEXITCODE) { exit $LASTEXITCODE }

$x64Dir = "target\$kind"
$x86Dir = "target\$x86\$kind"
Copy-Item "$x86Dir\dlli.exe" "$x64Dir\dlli-x86.exe" -Force
Copy-Item "$x64Dir\dlli.exe" "$x86Dir\dlli-x64.exe" -Force
"$x64Dir\dlli.exe and dlli-x86.exe"
"$x86Dir\dlli.exe and dlli-x64.exe"

if ($Dist) {
    $out = 'dist\dlli'
    if (Test-Path $out) { Remove-Item -Recurse -Force $out }
    New-Item -ItemType Directory $out | Out-Null
    # dlli-x86.exe calls back into dlli.exe: no dlli-x64.exe needed.
    Copy-Item "$x64Dir\dlli.exe" "$out\dlli.exe"
    Copy-Item "$x86Dir\dlli.exe" "$out\dlli-x86.exe"
    foreach ($d in 'decls', 'scripts', 'calls', 'examples') {
        New-Item -ItemType Directory "$out\$d" | Out-Null
    }
    Copy-Item -Recurse 'examples\sdl2' "$out\examples\sdl2"
    Copy-Item 'LICENSE-MIT', 'LICENSE-APACHE' $out
    # the fonts built into the exe
    Copy-Item -Recurse 'TUI\licenses' "$out\licenses"
    # A windowed program: & wouldn't wait for it.
    $p = Start-Process "$PWD\$out\dlli.exe" -ArgumentList '--default-settings', "`"$PWD\$out\dlli.toml`"" -Wait -PassThru
    if ($p.ExitCode) { throw "dlli.exe --default-settings failed ($($p.ExitCode))" }

    $7z = (Get-Command 7z -ErrorAction SilentlyContinue).Source
    if (-not $7z) { $7z = "$env:ProgramFiles\7-Zip\7z.exe" }
    if (-not (Test-Path $7z)) { throw '7z not found: install 7-Zip to make dist\dlli.7z' }
    if (Test-Path 'dist\dlli.7z') { Remove-Item 'dist\dlli.7z' }
    & $7z a -t7z -mx=9 'dist\dlli.7z' ".\$out" | Out-Null
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    "$out\ and dist\dlli.7z"
}

} finally {
    Pop-Location
}
