# Installs everything Stickler's Windows build needs, and clones the Mac's checkout.
# Run as an administrator (an SSH session as piperdeck is one). Safe to run again.
#   powershell -NoProfile -ExecutionPolicy Bypass -File setup-windows.ps1
$ErrorActionPreference = 'Stop'

$QtVersion = '6.12.1'
$QtRoot = 'C:\Qt'
$Clone = 'C:\src\stickler'
$Origin = 'piperdeck@10.211.55.2:/Users/piperdeck/Documents/stickler'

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

Install Python.Python.3.13 @('--scope', 'machine')
Install Git.Git
Install Kitware.CMake
Install Ninja-build.Ninja
Install Rustlang.Rustup
# clang: `ring` (the core's TLS) builds its ARM64 assembly with it; Visual Studio's own LLVM folder has no compiler.
Install LLVM.LLVM
# C++ for ARM64 and x64, with the Windows SDK (in the recommended set).
Install Microsoft.VisualStudio.2022.BuildTools @('--override',
    '--quiet --wait --norestart --nocache --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended --add Microsoft.VisualStudio.Component.VC.Tools.ARM64 --add Microsoft.VisualStudio.Component.VC.Tools.x86.x64')

$env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('Path', 'User') + ";$env:USERPROFILE\.cargo\bin;C:\Program Files\LLVM\bin"

Write-Host '== Rust'
rustup toolchain install stable --profile minimal
rustup default stable
rustup target add aarch64-pc-windows-msvc x86_64-pc-windows-msvc

$Python = 'C:\Program Files\Python313-arm64\python.exe'
$GetQt = Join-Path $PSScriptRoot 'get-qt.py'
foreach ($qt in @(
        @{ Arch = 'win64_msvc2022_arm64'; Host = 'windows_arm64'; Folder = 'msvc2022_arm64' },
        @{ Arch = 'win64_msvc2022_64'; Host = 'windows_x86'; Folder = 'msvc2022_64' })) {
    $out = Join-Path $QtRoot "$QtVersion\$($qt.Folder)"
    if (Test-Path "$out\bin\Qt6Core.dll") { Write-Host "== Qt $QtVersion $($qt.Folder): there already"; continue }
    Write-Host "== Qt $QtVersion $($qt.Folder)"
    & $Python -I $GetQt $QtVersion $qt.Arch $qt.Host $out qtimageformats
    if ($LASTEXITCODE -ne 0) { throw "Qt $($qt.Folder) didn't install" }
}

if (-not (Test-Path "$Clone\.git")) {
    Write-Host "== Cloning $Origin"
    New-Item -ItemType Directory -Force (Split-Path $Clone) | Out-Null
    git clone $Origin $Clone
    if ($LASTEXITCODE -ne 0) { throw "couldn't clone $Origin" }
}
Write-Host 'Done.'
