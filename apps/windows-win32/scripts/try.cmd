@echo off
rem Opens the trial note on the VM's desktop, from the build folder (not installed), in %TEMP%\goby-richedit-trial: never the real notes.
rem   scripts\try.cmd [home]   "home": All Notes, on some sample notes in %TEMP%\goby-home-trial.
setlocal
set EXE=%~dp0..\build\release\Goby.exe
set NOTE=%~dp0..\..\windows\trial\note.json
set WHAT=\"%NOTE%\"
if "%1"=="home" set WHAT=samples
powershell -NoProfile -Command "$a = New-ScheduledTaskAction -Execute '%EXE%' -Argument '%WHAT%'; $p = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive; $s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -Priority 4 -ExecutionTimeLimit 0; Register-ScheduledTask -TaskName 'Goby RichEdit trial' -Action $a -Principal $p -Settings $s -Force | Start-ScheduledTask"
