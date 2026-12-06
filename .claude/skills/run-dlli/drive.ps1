# Drives a dlli window from outside: brings it to the front, sends keys,
# clicks, scrolls, and saves a screenshot. See SKILL.md beside this file.
#
#   drive.ps1 -List                                  # visible windows, with titles and rects
#   drive.ps1 -Title "kernel32" -Timeout 30000 -Shot main.png
#   drive.ps1 -Title "kernel32" -Keys "%8" -Wait 2000 -Shot call.png
#   drive.ps1 -Title "Call" -Keys "^3" -Wait 1000 -Shot script.png
param(
    # The window: its title contains this and "dlli", or starts with this.
    [string]$Title,
    # A SendKeys string, sent at once: ^ ctrl, % alt, + shift, {ENTER}, {ESC}, {TAB}, {F5}.
    [string]$Keys = "",
    # Text typed one character at a time, 60 ms apart, so completion keeps up.
    [string]$Type = "",
    # Where to save a PNG of the window.
    [string]$Shot = "",
    # A click, in pixels from the window's top-left corner.
    [int]$ClickX = -1,
    [int]$ClickY = -1,
    [switch]$Right,
    # Drag from the click point to here, with the button down.
    [int]$DragX = -1,
    [int]$DragY = -1,
    # Moves the pointer there without clicking (rest it for hover cards).
    [int]$MoveX = -1,
    [int]$MoveY = -1,
    # Wheel notches at the pointer: positive scrolls up, negative down.
    [int]$Wheel = 0,
    # Keys held down through the click or drag: any of ctrl, alt, shift.
    [string]$Hold = "",
    # ms to wait after the input, before the screenshot.
    [int]$Wait = 400,
    # ms to keep looking for the window before giving up (for a fresh launch).
    [int]$Timeout = 0,
    # Lists visible windows that have a title, then exits.
    [switch]$List
)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public class W {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint f, IntPtr e);
  public struct RECT { public int L, T, R, B; }
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  public static string Text(IntPtr h) { var sb = new System.Text.StringBuilder(512); GetWindowText(h, sb, 512); return sb.ToString(); }
  // FindWindow needs the whole title, and dlli's main one has an em dash
  // in it ("kernel32.dll — x64"), so this matches part of it instead.
  public static IntPtr Find(string part) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => {
      if (!IsWindowVisible(h)) return true;
      var t = Text(h);
      if (t.Contains(part) && t.Contains("dlli") || t.StartsWith(part)) { found = h; return false; }
      return true;
    }, IntPtr.Zero);
    return found;
  }
  public static List<IntPtr> All() {
    var all = new List<IntPtr>();
    EnumWindows((h, l) => { if (IsWindowVisible(h) && Text(h).Length > 0) all.Add(h); return true; }, IntPtr.Zero);
    return all;
  }
}
"@
# Real pixels for window rects and screenshots, whatever the display scale.
[W]::SetProcessDPIAware() | Out-Null

if ($List) {
    foreach ($w in [W]::All()) {
        $r = New-Object W+RECT
        [W]::GetWindowRect($w, [ref]$r) | Out-Null
        Write-Output ("{0,-50} {1},{2} {3}x{4}" -f [W]::Text($w), $r.L, $r.T, ($r.R - $r.L), ($r.B - $r.T))
    }
    exit 0
}

$until = (Get-Date).AddMilliseconds($Timeout)
while ($true) {
    $h = [W]::Find($Title)
    if ($h -ne [IntPtr]::Zero -or (Get-Date) -ge $until) { break }
    Start-Sleep -Milliseconds 250
}
if ($h -eq [IntPtr]::Zero) { Write-Output "no window '$Title'"; exit 1 }
[W]::SetForegroundWindow($h) | Out-Null
Start-Sleep -Milliseconds 150
$r = New-Object W+RECT
[W]::GetWindowRect($h, [ref]$r) | Out-Null
if ($MoveX -ge 0) { [W]::SetCursorPos($r.L + $MoveX, $r.T + $MoveY) | Out-Null }
$vks = @{ ctrl = 0x11; alt = 0x12; shift = 0x10 }
$held = @($Hold -split ',' | Where-Object { $_ } | ForEach-Object { [byte]$vks[$_.Trim()] })
if ($ClickX -ge 0) {
    foreach ($vk in $held) { [W]::keybd_event($vk, 0, 0, [IntPtr]::Zero) }
    [W]::SetCursorPos($r.L + $ClickX, $r.T + $ClickY) | Out-Null
    Start-Sleep -Milliseconds 80
    $dn = if ($Right) { 8 } else { 2 }; $up = if ($Right) { 16 } else { 4 }
    [W]::mouse_event($dn, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 40
    if ($DragX -ge 0) {
        foreach ($k in 1..10) { [W]::SetCursorPos($r.L + $ClickX + ($DragX - $ClickX) * $k / 10, $r.T + $ClickY + ($DragY - $ClickY) * $k / 10) | Out-Null; Start-Sleep -Milliseconds 30 }
    }
    [W]::mouse_event($up, 0, 0, 0, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 120
    [array]::Reverse($held)
    foreach ($vk in $held) { [W]::keybd_event($vk, 0, 2, [IntPtr]::Zero) }
}
if ($Wheel -ne 0) { foreach ($k in 1..[math]::Abs($Wheel)) { [W]::mouse_event(0x0800, 0, 0, [BitConverter]::ToUInt32([BitConverter]::GetBytes([int](120 * [math]::Sign($Wheel))), 0), [IntPtr]::Zero); Start-Sleep -Milliseconds 60 } }
if ($Keys) { [System.Windows.Forms.SendKeys]::SendWait($Keys) }
if ($Type) { foreach ($ch in $Type.ToCharArray()) { [System.Windows.Forms.SendKeys]::SendWait([string]$ch); Start-Sleep -Milliseconds 60 } }
Start-Sleep -Milliseconds $Wait
if ($Shot) {
    [W]::GetWindowRect($h, [ref]$r) | Out-Null
    $w = $r.R - $r.L; $ht = $r.B - $r.T
    $bmp = New-Object System.Drawing.Bitmap $w, $ht
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($r.L, $r.T, 0, 0, $bmp.Size)
    # .NET's current directory isn't PowerShell's: resolve against $PWD.
    $Shot = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Shot)
    $bmp.Save($Shot)
    Write-Output "saved $Shot ($w x $ht) at $($r.L),$($r.T): $([W]::Text($h))"
}
