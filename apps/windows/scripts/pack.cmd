@echo off
rem Makes the installers and updates testers get, for ARM64 and x64, in build\releases (specs/apps/windows.md, "Installing and updates").
rem   scripts\pack.cmd <version>
rem Needs vpk (setup-windows.ps1). It publishes nothing. `pack.cmd <version> arm64` makes only that one, for trials.
setlocal
if "%~1"=="" echo Say which version: scripts\pack.cmd 0.10.0& exit /b 1
rem Not "Goby": Velopack installs in %LOCALAPPDATA%\<this>, and uninstalling deletes all of it. The notes are in %LOCALAPPDATA%\Goby.
set ID=app.gobynotes.windows
set GOBY_VERSION=%~1
set OUT=%~dp0..\build\releases
if exist "%OUT%" rmdir /s /q "%OUT%"
call :pack arm64 arm64 aarch64-pc-windows-msvc %1 || exit /b 1
if "%~2"=="arm64" goto made
call :pack x64 arm64_x64 x86_64-pc-windows-msvc %1 || exit /b 1
:made
echo Made in %OUT%
exit /b 0

:pack
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvarsall.bat" %2 >nul || exit /b 1
set PATH=%USERPROFILE%\.cargo\bin;%PATH%;C:\Program Files\LLVM\bin
set CARGO_TARGET_DIR=%~dp0..\build\pack
rem With Visual C++'s runtime in it: a new PC may not have that.
set RUSTFLAGS=-C target-feature=+crt-static
cargo build -q --release --locked --bin Goby --target %3 --manifest-path "%~dp0..\Cargo.toml" || exit /b 1
set APP=%~dp0..\build\pack\app-%1
if exist "%APP%" rmdir /s /q "%APP%"
mkdir "%APP%" || exit /b 1
copy /y "%CARGO_TARGET_DIR%\%3\release\Goby.exe" "%APP%\" >nul || exit /b 1
"%~dp0..\build\tools\vpk.exe" pack --packId %ID% --packVersion %4 --packDir "%APP%" --mainExe Goby.exe --packTitle Goby --packAuthors Goby --icon "%~dp0..\goby.ico" --runtime win-%1 --channel win-%1 --shortcuts StartMenuRoot --delta None --noPortable --outputDir "%OUT%" --skip-updates || exit /b 1
exit /b 0
