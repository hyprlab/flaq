# Saves the Flaq window's client area as a PNG (run in the session).
param([Parameter(Mandatory)][string]$Out)
Add-Type -AssemblyName System.Drawing
. "$PSScriptRoot\window.ps1"
$x, $y, $w, $h = FlaqWindow
Start-Sleep -Milliseconds 300
$bmp = New-Object System.Drawing.Bitmap $w, $h
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($x, $y, 0, 0, $bmp.Size)
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
