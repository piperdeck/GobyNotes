@echo off
rem Runs the live checks (or "perf") on the VM's desktop, in the signed-in session, since one started over SSH has none.
rem   scripts\live.cmd [perf | ime | home [perf | ime]]   "home": All Notes' own.
setlocal
set EXE=%~dp0..\build\release\checks.exe
set WHAT=%1
if "%WHAT%"=="" set WHAT=live
set LOG=%~dp0..\build\%WHAT%.txt
if not "%WHAT%"=="home" goto start
set EXE=%~dp0..\build\release\checks_home.exe
set WHAT=%2
if "%WHAT%"=="" set WHAT=live
set LOG=%~dp0..\build\home-%WHAT%.txt
:start
if exist "%LOG%" del "%LOG%"
rem (Through PowerShell, since schtasks can't make one that runs on battery, or at normal priority: they're below it.)
powershell -NoProfile -Command "$a = New-ScheduledTaskAction -Execute '%EXE%' -Argument '%WHAT% \"%LOG%\"'; $p = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive; $s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -Priority 4; Register-ScheduledTask -TaskName 'Goby RichEdit live' -Action $a -Principal $p -Settings $s -Force | Start-ScheduledTask" || exit /b 1
for /l %%i in (1,1,120) do (
    if exist "%LOG%" goto done
    ping -n 2 127.0.0.1 >nul
)
echo Nothing after 2 minutes: is anyone signed in to the VM's desktop?
:done
schtasks /delete /tn "Goby RichEdit live" /f >nul
type "%LOG%"
