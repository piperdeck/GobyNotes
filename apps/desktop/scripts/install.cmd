@echo off
rem Builds the ARM64 app (with its checks), installs it in %LOCALAPPDATA%\Programs\Goby with Qt's DLLs, and starts
rem it on the VM's desktop, quitting the copy that's running first (specs/apps/windows.md, "The app on the desktop").
rem   scripts\install.cmd
setlocal
set HERE=%~dp0..
call "%~dp0build.cmd" arm64 || exit /b 1
set APP=%LOCALAPPDATA%\Programs\Goby
set QT=C:\Qt\6.12.1\msvc2022_arm64
rem A program started over SSH has no desktop, so quitting and starting go through scheduled tasks that run in the
rem signed-in session. Quitting asks the window to close (not killed), so it saves first.
rem Only the copy installed here: another program called goby.exe (another build) is left alone.
if not exist "%APP%" mkdir "%APP%"
copy /y "%~dp0quit.ps1" "%APP%\" >nul || exit /b 1
schtasks /create /tn "Goby quit" /tr "powershell -NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File \"%APP%\quit.ps1\"" /sc once /st 00:00 /it /f >nul 2>&1 || exit /b 1
schtasks /create /tn "Goby" /tr "\"%APP%\goby.exe\"" /sc once /st 00:00 /it /f >nul 2>&1 || exit /b 1
rem schtasks makes tasks that only start on mains power, and Goby's would be stopped after 72 hours: neither, here.
powershell -NoProfile -Command "foreach ($t in 'Goby quit', 'Goby') { Set-ScheduledTask -TaskName $t -Settings (New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit 0) | Out-Null }" || exit /b 1
schtasks /run /tn "Goby quit" >nul
for /l %%i in (1,1,20) do (
    powershell -NoProfile -Command "if (Get-Process goby -ErrorAction SilentlyContinue | Where-Object Path -eq '%APP%\goby.exe') { exit 1 }" && goto quit
    rem A second's wait that works without a console (timeout needs one).
    ping -n 2 127.0.0.1 >nul
)
echo Goby didn't quit; not installed.
exit /b 1
:quit
rem The app from before the rename to Goby: quit it (its scratch note moves when Goby starts), then remove it.
schtasks /run /tn "Stickler quit" >nul 2>&1 && ping -n 4 127.0.0.1 >nul
schtasks /delete /tn "Stickler quit" /f >nul 2>&1
schtasks /delete /tn "Stickler" /f >nul 2>&1
if exist "%LOCALAPPDATA%\Programs\Stickler" rmdir /s /q "%LOCALAPPDATA%\Programs\Stickler"
powershell -NoProfile -Command "Remove-Item -ErrorAction SilentlyContinue ([Environment]::GetFolderPath('Programs') + '\Stickler.lnk')"
if not exist "%APP%" mkdir "%APP%"
copy /y "%HERE%\build\arm64\goby.exe" "%APP%\" >nul || exit /b 1
"%QT%\bin\windeployqt.exe" --release --no-translations --no-system-d3d-compiler --no-opengl-sw --no-compiler-runtime "%APP%\goby.exe" >nul || exit /b 1
rem A Start menu shortcut, so Search finds it.
powershell -NoProfile -Command "$s = (New-Object -ComObject WScript.Shell).CreateShortcut([Environment]::GetFolderPath('Programs') + '\Goby.lnk'); $s.TargetPath = '%APP%\goby.exe'; $s.WorkingDirectory = '%APP%'; $s.Save()" || exit /b 1
schtasks /run /tn "Goby" >nul || exit /b 1
echo Installed in %APP% and started.
