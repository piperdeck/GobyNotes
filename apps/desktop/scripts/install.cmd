@echo off
rem Builds the ARM64 app (with its checks), installs it in %LOCALAPPDATA%\Programs\Stickler with Qt's DLLs, and starts
rem it on the VM's desktop, quitting the copy that's running first (specs/apps/windows.md, "The app on the desktop").
rem   scripts\install.cmd
setlocal
set HERE=%~dp0..
call "%~dp0build.cmd" arm64 || exit /b 1
set APP=%LOCALAPPDATA%\Programs\Stickler
set QT=C:\Qt\6.12.1\msvc2022_arm64
rem A program started over SSH has no desktop, so quitting and starting go through scheduled tasks that run in the
rem signed-in session. Quitting asks the window to close (no /f), so it saves first.
schtasks /create /tn "Stickler quit" /tr "taskkill /im stickler.exe" /sc once /st 00:00 /it /f >nul 2>&1 || exit /b 1
schtasks /create /tn "Stickler" /tr "\"%APP%\stickler.exe\"" /sc once /st 00:00 /it /f >nul 2>&1 || exit /b 1
schtasks /run /tn "Stickler quit" >nul
for /l %%i in (1,1,20) do (
    tasklist /fi "imagename eq stickler.exe" | find /i "stickler.exe" >nul || goto quit
    rem A second's wait that works without a console (timeout needs one).
    ping -n 2 127.0.0.1 >nul
)
echo Stickler didn't quit; not installed.
exit /b 1
:quit
if not exist "%APP%" mkdir "%APP%"
copy /y "%HERE%\build\arm64\stickler.exe" "%APP%\" >nul || exit /b 1
"%QT%\bin\windeployqt.exe" --release --no-translations --no-system-d3d-compiler --no-opengl-sw --no-compiler-runtime "%APP%\stickler.exe" >nul || exit /b 1
rem A Start menu shortcut, so Search finds it.
powershell -NoProfile -Command "$s = (New-Object -ComObject WScript.Shell).CreateShortcut([Environment]::GetFolderPath('Programs') + '\Stickler.lnk'); $s.TargetPath = '%APP%\stickler.exe'; $s.WorkingDirectory = '%APP%'; $s.Save()" || exit /b 1
schtasks /run /tn "Stickler" >nul || exit /b 1
echo Installed in %APP% and started.
