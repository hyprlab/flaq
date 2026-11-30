# The Flaq window's client area on screen, in physical pixels:
# "left top width height". Shared by shot.ps1 and click.ps1.
Add-Type @"
using System; using System.Runtime.InteropServices;
public class W {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
}
"@
[W]::SetProcessDPIAware() | Out-Null
function FlaqWindow {
    $h = (Get-Process flaq -ErrorAction Stop | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1).MainWindowHandle
    [W]::SetForegroundWindow($h) | Out-Null
    $r = New-Object W+RECT; [W]::GetClientRect($h, [ref]$r) | Out-Null
    $p = New-Object W+POINT; [W]::ClientToScreen($h, [ref]$p) | Out-Null
    return @($p.X, $p.Y, ($r.R - $r.L), ($r.B - $r.T))
}
