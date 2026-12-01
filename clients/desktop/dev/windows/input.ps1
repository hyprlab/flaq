# Clicks in the Flaq window (physical pixels from its client area's corner),
# or presses keys by name with real scan codes, which GPUI needs: SendKeys'
# Tab and Enter never reach it. Run in the session.
#   input.ps1 -Click "x,y" [-Right|-Move]   input.ps1 -Keys ctrl+k,esc
#   input.ps1 -Text "words"
param([string]$Click, [switch]$Right, [switch]$Move, [string[]]$Keys, [string]$Text)
. "$PSScriptRoot\window.ps1"
Add-Type @"
using System; using System.Runtime.InteropServices;
public class I {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, IntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, IntPtr extra);
  [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint code, uint type);
}
"@
$wx, $wy, $null, $null = FlaqWindow
Start-Sleep -Milliseconds 200
if ($Click) {
    $cx, $cy = $Click.Split(",") | ForEach-Object { [int]$_ }
    [I]::SetCursorPos($wx + $cx, $wy + $cy) | Out-Null
    Start-Sleep -Milliseconds 200
    if ($Move) { exit }
    $down, $up = if ($Right) { 0x8, 0x10 } else { 0x2, 0x4 }
    [I]::mouse_event($down, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 40
    [I]::mouse_event($up, 0, 0, 0, [IntPtr]::Zero)
}
$vks = @{ tab = 0x09; enter = 0x0D; esc = 0x1B; ctrl = 0x11; shift = 0x10; alt = 0x12; down = 0x28; up = 0x26; left = 0x25; right = 0x27; slash = 0xBF }
function press($vk, $up) { $sc = [byte][I]::MapVirtualKey($vk, 0); [I]::keybd_event([byte]$vk, $sc, $(if ($up) { 2 } else { 0 }), [IntPtr]::Zero) }
foreach ($k in $Keys) {
    $parts = $k.Split("+") | ForEach-Object { if ($vks.ContainsKey($_)) { $vks[$_] } else { [int][char]$_.ToUpper() } }
    foreach ($p in $parts) { press $p $false; Start-Sleep -Milliseconds 30 }
    [array]::Reverse($parts); foreach ($p in $parts) { press $p $true; Start-Sleep -Milliseconds 30 }
    Start-Sleep -Milliseconds 150
}
if ($Text) {
    Add-Type -AssemblyName System.Windows.Forms
    [System.Windows.Forms.SendKeys]::SendWait($Text)
}
