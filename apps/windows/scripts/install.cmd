@echo off
rem Builds and checks the app, installs it, and starts it on the VM's desktop, quitting the copy that's running first.
rem   scripts\install.cmd
setlocal
set NAME=Goby
call "%~dp0build.cmd" || exit /b 1
set APP=%LOCALAPPDATA%\Programs\%NAME%
if not exist "%APP%" mkdir "%APP%"
rem Over SSH there's no desktop, so quitting and starting go through a task in the signed-in session. `quit` saves first.
if exist "%APP%\Goby.exe" call :task quit || exit /b 1
powershell -NoProfile -Command "for ($i = 0; $i -lt 40; $i++) { if (-not (Get-Process Goby -ErrorAction SilentlyContinue | Where-Object Path -eq '%APP%\Goby.exe')) { exit 0 }; Start-Sleep -Milliseconds 500 }; exit 1" || (echo Goby didn't quit; not installed.& exit /b 1)
copy /y "%~dp0..\build\release\Goby.exe" "%APP%\" >nul || exit /b 1
rem A Start menu shortcut, so Search finds it.
powershell -NoProfile -Command "$s = (New-Object -ComObject WScript.Shell).CreateShortcut([Environment]::GetFolderPath('Programs') + '\%NAME%.lnk'); $s.TargetPath = '%APP%\Goby.exe'; $s.WorkingDirectory = '%APP%'; $s.Save()" || exit /b 1
rem Links to notes open in it, from other programs too; `stickler:` is what they started with before the rename.
for %%S in (goby stickler) do (
  reg add "HKCU\Software\Classes\%%S" /ve /d "URL:Goby note" /f >nul || exit /b 1
  reg add "HKCU\Software\Classes\%%S" /v "URL Protocol" /d "" /f >nul || exit /b 1
  reg add "HKCU\Software\Classes\%%S\shell\open\command" /ve /d "\"%APP%\Goby.exe\" \"%%%%1\"" /f >nul || exit /b 1
)
call :task || exit /b 1
echo Installed in %APP% and started.
exit /b 0

:task
powershell -NoProfile -Command "$ErrorActionPreference = 'Stop'; $w = @{}; if ('%1') { $w.Argument = '%1' }; $a = New-ScheduledTaskAction -Execute '%APP%\Goby.exe' @w; $p = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive; $s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -Priority 4 -ExecutionTimeLimit 0; Register-ScheduledTask -TaskName '%NAME%%1' -Action $a -Principal $p -Settings $s -Force | Start-ScheduledTask; Start-Sleep 1"
exit /b %errorlevel%
