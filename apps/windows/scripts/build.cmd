@echo off
rem Builds Goby (ARM64, release) and runs its checks, in the VM (specs/apps/windows.md).
rem   scripts\build.cmd [app]   "app" leaves out the checks.
rem Needs only what apps\desktop\scripts\setup-windows.ps1 installs. Everything goes in build\.
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvarsall.bat" arm64 >nul || exit /b 1
rem clang is for `ring`'s ARM64 assembly.
set PATH=%USERPROFILE%\.cargo\bin;%PATH%;C:\Program Files\LLVM\bin
set CARGO_TARGET_DIR=%~dp0..\build
cargo build -q --release --locked --manifest-path "%~dp0..\Cargo.toml" || exit /b 1
if "%1"=="app" exit /b 0
"%~dp0..\build\release\checks.exe" || exit /b 1
"%~dp0..\build\release\checks_home.exe" || exit /b 1
