@echo off
rem Opens the trial note on the VM's desktop, from the build folder (not installed), in %TEMP%\goby-richedit-trial: never the real notes.
setlocal
set EXE=%~dp0..\build\release\Goby.exe
set NOTE=%~dp0..\..\windows\trial\note.json
powershell -NoProfile -Command "$a = New-ScheduledTaskAction -Execute '%EXE%' -Argument '\"%NOTE%\"'; $p = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive; $s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit 0; Register-ScheduledTask -TaskName 'Goby RichEdit trial' -Action $a -Principal $p -Settings $s -Force | Start-ScheduledTask"
