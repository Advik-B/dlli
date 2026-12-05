# Builds dlli for x64 and x86 and puts each beside the other, so either one
# can call into modules of the other bitness:
#   target\release\dlli.exe + dlli-x86.exe
#   target\i686-pc-windows-msvc\release\dlli.exe + dlli-x64.exe
# -Debug builds the debug profile instead (what `cargo run` uses).
param([switch]$Debug)
$ErrorActionPreference = 'Stop'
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

} finally {
    Pop-Location
}
