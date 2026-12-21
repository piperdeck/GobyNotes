@echo off
rem Builds Goby for Windows and runs its checks, in the VM (specs/apps/windows.md, "Building and testing").
rem   scripts\build.cmd [arm64|x64]   from apps\desktop, or anywhere: paths are from this script's folder.
rem The build goes in build\<arch> beside the sources; Qt is C:\Qt\6.12.1.
setlocal
set ARCH=%1
if "%ARCH%"=="" set ARCH=arm64
set HERE=%~dp0..
set VS=C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvarsall.bat
if "%ARCH%"=="arm64" (
    set VCARCH=arm64
    set QT=C:\Qt\6.12.1\msvc2022_arm64
    set TARGET=aarch64-pc-windows-msvc
) else (
    set VCARCH=arm64_amd64
    set QT=C:\Qt\6.12.1\msvc2022_64
    set TARGET=x86_64-pc-windows-msvc
)
call "%VS%" %VCARCH% >nul || exit /b 1
rem clang is only for `ring`'s ARM64 assembly, so it goes last, and CMake is told to use MSVC.
set PATH=%QT%\bin;%USERPROFILE%\.cargo\bin;%PATH%;C:\Program Files\LLVM\bin
cmake -S "%HERE%" -B "%HERE%\build\%ARCH%" -G Ninja -DCMAKE_CXX_COMPILER=cl -DCMAKE_BUILD_TYPE=RelWithDebInfo -DCMAKE_PREFIX_PATH="%QT%" -DRust_CARGO_TARGET=%TARGET% || exit /b 1
cmake --build "%HERE%\build\%ARCH%" || exit /b 1
if "%ARCH%"=="arm64" ctest --test-dir "%HERE%\build\%ARCH%" --output-on-failure || exit /b 1
rem The core's own tests, in this environment (clang for `ring`), which a bare SSH session lacks.
if "%ARCH%"=="arm64" cargo test -q --manifest-path "%HERE%\..\..\core\Cargo.toml" || exit /b 1
