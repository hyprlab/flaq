# Builds Flaq-<version>-x86_64.msi in clients/desktop/dist on Windows: the
# app in release mode, WinSparkle for its updates, then the installer
# (flaq.wxs) with WiX 5.
#
#   powershell -ExecutionPolicy Bypass -File clients\desktop\packaging\windows\build-msi.ps1
#
# Needs Rust with the MSVC tools, and the WiX 5 tool (docs/DESKTOP.md); WIX
# names wix.exe when it isn't on the PATH.
$ErrorActionPreference = "Stop"
$Here = $PSScriptRoot
$Desktop = (Resolve-Path "$Here\..\..").Path
$Repo = (Resolve-Path "$Desktop\..\..").Path
$Wix = if ($env:WIX) { $env:WIX } else { "wix" }

# Flaq's version: the workspace's, which every crate takes (tools/version.py).
$Version = (Select-String -Path "$Repo\Cargo.toml" -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches[0].Groups[1].Value
# Windows Installer takes numbers only: 1.2.0-beta.3 installs as 1.2.0.
$MsiVersion = ($Version -split "-")[0]

Push-Location $Repo
try {
    cargo build --release --locked -p flaq-desktop
    if ($LASTEXITCODE) { throw "cargo build failed" }
    $Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$Repo\target" }
    # WinSparkle, which updates the app (updates.rs): this release, checked.
    $Sparkle = "0.9.4"
    $SparkleSha256 = "6037df37fc263bd1650a1c4949681a9d40ffe991d01f35892a406cb5d103c976"
    $SparkleDir = "$Target\winsparkle-$Sparkle"
    if (-not (Test-Path "$SparkleDir\WinSparkle.dll")) {
        $Zip = "$Target\winsparkle-$Sparkle.zip"
        Invoke-WebRequest "https://github.com/vslavik/winsparkle/releases/download/v$Sparkle/WinSparkle-$Sparkle.zip" -OutFile $Zip
        if ((Get-FileHash $Zip -Algorithm SHA256).Hash -ne $SparkleSha256) { throw "WinSparkle's download doesn't match its checksum" }
        Expand-Archive $Zip "$SparkleDir\zip" -Force
        Copy-Item "$SparkleDir\zip\WinSparkle-$Sparkle\x64\Release\WinSparkle.dll", "$SparkleDir\zip\WinSparkle-$Sparkle\COPYING" $SparkleDir
    }
    New-Item -ItemType Directory -Force "$Desktop\dist" | Out-Null
    $Msi = "$Desktop\dist\Flaq-$Version-x86_64.msi"
    & $Wix build "$Here\flaq.wxs" -arch x64 -o $Msi `
        -d "Version=$Version" -d "MsiVersion=$MsiVersion" `
        -d "Exe=$Target\release\flaq.exe" -d "Icon=$Here\flaq.ico" -d "WinSparkle=$SparkleDir"
    if ($LASTEXITCODE) { throw "wix build failed" }
    Remove-Item "$Desktop\dist\Flaq-$Version-x86_64.wixpdb" -ErrorAction SilentlyContinue
    $Msi
} finally {
    Pop-Location
}
