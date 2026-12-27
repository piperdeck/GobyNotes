# Installs everything Goby's Windows build needs, and clones the Mac's checkout.
# Run as an administrator (an SSH session as piperdeck is one). Safe to run again.
#   powershell -NoProfile -ExecutionPolicy Bypass -File setup-windows.ps1
$ErrorActionPreference = 'Stop'

$Clone = 'C:\src\stickler'
$Origin = 'piperdeck@10.211.55.2:/Users/piperdeck/Documents/GobyNotes'

# winget's "already installed" and "no newer version" codes aren't failures.
$Fine = @(0, -1978335189, -1978335135)
function Install($id, [string[]]$extra = @()) {
    # Skip what's installed: run again, Visual Studio's installer fails rather than doing nothing.
    winget list --id $id -e --accept-source-agreements --disable-interactivity | Out-Null
    if ($LASTEXITCODE -eq 0) { Write-Host "== $id`: there already"; return }
    Write-Host "== $id"
    winget install --id $id -e --silent --accept-source-agreements --accept-package-agreements --disable-interactivity @extra
    if ($Fine -notcontains $LASTEXITCODE) { throw "winget couldn't install $id ($LASTEXITCODE)" }
}

Install Git.Git
Install Rustlang.Rustup
# clang: `ring` (the core's TLS) builds its ARM64 assembly with it; Visual Studio's own LLVM folder has no compiler.
Install LLVM.LLVM
# Only for vpk, which makes the installer; Goby itself doesn't use .NET.
Install Microsoft.DotNet.SDK.10
# C++ for ARM64 and x64, with the Windows SDK (in the recommended set).
Install Microsoft.VisualStudio.2022.BuildTools @('--override',
    '--quiet --wait --norestart --nocache --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended --add Microsoft.VisualStudio.Component.VC.Tools.ARM64 --add Microsoft.VisualStudio.Component.VC.Tools.x86.x64')

$env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('Path', 'User') + ";$env:USERPROFILE\.cargo\bin;C:\Program Files\LLVM\bin"

Write-Host '== Rust'
rustup toolchain install stable --profile minimal
rustup default stable
rustup target add aarch64-pc-windows-msvc x86_64-pc-windows-msvc

if (-not (Test-Path "$Clone\.git")) {
    Write-Host "== Cloning $Origin"
    New-Item -ItemType Directory -Force (Split-Path $Clone) | Out-Null
    git clone $Origin $Clone
    if ($LASTEXITCODE -ne 0) { throw "couldn't clone $Origin" }
}

# vpk makes the installer and updates (scripts\pack.cmd). The same version as the `velopack` crate in Cargo.toml.
$Vpk = '1.2.161'
$Tools = "$Clone\apps\windows\build\tools"
if (-not (Test-Path "$Tools\vpk.exe")) {
    Write-Host '== vpk'
    $env:DOTNET_CLI_TELEMETRY_OPTOUT = '1'
    & 'C:\Program Files\dotnet\dotnet.exe' tool install vpk --version $Vpk --tool-path $Tools
    if ($LASTEXITCODE -ne 0) { throw "couldn't install vpk ($LASTEXITCODE)" }
}
Write-Host 'Done.'
