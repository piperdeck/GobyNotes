@echo off
rem Builds the WPF trial (ARM64, release) and runs its checks, in the VM (specs/long/2026-12-23-wpf-trial.md).
rem   scripts\build.cmd [app]   "app" leaves out the core's own tests.
rem Needs the .NET 10 SDK beside what apps\desktop\scripts\setup-windows.ps1 installs. Everything goes in build\.
setlocal
set HERE=%~dp0..
set CORE=%HERE%\..\..\core
set OUT=%HERE%\build\rust
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvarsall.bat" arm64 >nul || exit /b 1
rem clang is for `ring`'s ARM64 assembly.
set PATH=%USERPROFILE%\.cargo\bin;%PATH%;C:\Program Files\LLVM\bin;C:\Program Files\dotnet
set DOTNET_CLI_TELEMETRY_OPTOUT=1
set DOTNET_NOLOGO=1
if not exist "%HERE%\build\tools\bin\uniffi-bindgen-cs.exe" (
    cargo install -q uniffi-bindgen-cs --git https://github.com/NordSecurity/uniffi-bindgen-cs --tag v0.12.1+v0.32.2 --locked --root "%HERE%\build\tools" || exit /b 1
)
cargo build -q --release --manifest-path "%CORE%\Cargo.toml" -p goby-core || exit /b 1
if not exist "%OUT%" mkdir "%OUT%"
copy /y "%CORE%\target\release\goby_core.dll" "%OUT%\" >nul || exit /b 1
pushd "%CORE%"
"%HERE%\build\tools\bin\uniffi-bindgen-cs.exe" --library --no-format --out-dir "%OUT%" "%OUT%\goby_core.dll" || (popd & exit /b 1)
popd
rem vcvarsall's, which .NET would build into a folder named after.
set Platform=
dotnet build -c Release -v quiet "%HERE%\tests\Goby.Checks.csproj" || exit /b 1
"%HERE%\build\bin\Goby.Checks\Release\net10.0-windows\Goby.Checks.exe" || exit /b 1
if not "%1"=="app" cargo test -q --manifest-path "%CORE%\Cargo.toml" || exit /b 1
