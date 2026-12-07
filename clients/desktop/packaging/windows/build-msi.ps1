# Builds Flaq-<version>-<arch>.msi in clients/desktop/dist on Windows: the
# app in release mode, WinSparkle for its updates, then the installer
# (flaq.wxs) with WiX 5. -Arch aarch64 builds the ARM64 one, cross-compiled
# on an x64 machine.
#
#   powershell -ExecutionPolicy Bypass -File clients\desktop\packaging\windows\build-msi.ps1 [-Arch aarch64]
#
# Needs Rust with the MSVC tools, and the WiX 5 tool (docs/DESKTOP.md); for
# ARM64, the Build Tools' MSVC ARM64 and C++ Clang components and Rust's
# aarch64-pc-windows-msvc target. WIX names wix.exe when it isn't on the PATH.
param([ValidateSet("x86_64", "aarch64")][string]$Arch = "x86_64")
$ErrorActionPreference = "Stop"
$Here = $PSScriptRoot
$Desktop = (Resolve-Path "$Here\..\..").Path
$Repo = (Resolve-Path "$Desktop\..\..").Path
$Wix = if ($env:WIX) { $env:WIX } else { "wix" }

# Flaq's version: the workspace's, which every crate takes (tools/version.py).
$Version = (Select-String -Path "$Repo\Cargo.toml" -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches[0].Groups[1].Value
# Windows Installer takes numbers only: 1.2.0-beta.3 installs as 1.2.0.
$MsiVersion = ($Version -split "-")[0]
# Rust's target, WinSparkle's folder and WiX's name for each processor.
$Triple, $SparkleArch, $WixArch = @{
    x86_64 = @("x86_64-pc-windows-msvc", "x64", "x64")
    aarch64 = @("aarch64-pc-windows-msvc", "ARM64", "arm64")
}[$Arch]
if ($Arch -eq "aarch64" -and -not (Get-Command clang -ErrorAction SilentlyContinue)) {
    # ring and aws-lc assemble their ARM64 code with clang: Visual Studio's
    # own (its C++ Clang component), for this machine's processor.
    $HostArch = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "ARM64" } else { "x64" }
    $Vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    $Llvm = & $Vswhere -latest -products * -find "VC\Tools\Llvm\$HostArch\bin" | Select-Object -First 1
    if (-not $Llvm) { throw "ARM64 needs clang: Visual Studio's C++ Clang component, or LLVM on the PATH" }
    $env:PATH = "$Llvm;$env:PATH"
}

Push-Location $Repo
try {
    cargo build --release --locked -p flaq-desktop --target $Triple
    if ($LASTEXITCODE) { throw "cargo build failed" }
    $Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$Repo\target" }
    # WinSparkle, which updates the app (updates.rs): this release, checked.
    $Sparkle = "0.9.4"
    $SparkleSha256 = "6037df37fc263bd1650a1c4949681a9d40ffe991d01f35892a406cb5d103c976"
    $SparkleDir = "$Target\winsparkle-$Sparkle-$SparkleArch"
    if (-not (Test-Path "$SparkleDir\WinSparkle.dll")) {
        $Zip = "$Target\winsparkle-$Sparkle.zip"
        Invoke-WebRequest "https://github.com/vslavik/winsparkle/releases/download/v$Sparkle/WinSparkle-$Sparkle.zip" -OutFile $Zip
        if ((Get-FileHash $Zip -Algorithm SHA256).Hash -ne $SparkleSha256) { throw "WinSparkle's download doesn't match its checksum" }
        Expand-Archive $Zip "$SparkleDir\zip" -Force
        Copy-Item "$SparkleDir\zip\WinSparkle-$Sparkle\$SparkleArch\Release\WinSparkle.dll", "$SparkleDir\zip\WinSparkle-$Sparkle\COPYING" $SparkleDir
    }
    New-Item -ItemType Directory -Force "$Desktop\dist" | Out-Null
    $Msi = "$Desktop\dist\Flaq-$Version-$Arch.msi"
    & $Wix build "$Here\flaq.wxs" -arch $WixArch -o $Msi `
        -d "Version=$Version" -d "MsiVersion=$MsiVersion" `
        -d "Exe=$Target\$Triple\release\flaq.exe" -d "Icon=$Here\flaq.ico" -d "WinSparkle=$SparkleDir"
    if ($LASTEXITCODE) { throw "wix build failed" }
    Remove-Item "$Desktop\dist\Flaq-$Version-$Arch.wixpdb" -ErrorAction SilentlyContinue
    $Msi
} finally {
    Pop-Location
}
