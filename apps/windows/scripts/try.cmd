@echo off
rem Opens the trial note on the VM's desktop, from the build folder (not installed), in %TEMP%\goby-wpf-trial: never the real notes.
setlocal
set EXE=%~dp0..\build\bin\Goby\Release\net10.0-windows\Goby.exe
set NOTE=%~dp0..\trial\note.json
powershell -NoProfile -Command "$a = New-ScheduledTaskAction -Execute '%EXE%' -Argument '\"%NOTE%\"'; $p = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive; $s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit 0; Register-ScheduledTask -TaskName 'Goby WPF trial' -Action $a -Principal $p -Settings $s -Force | Start-ScheduledTask"
