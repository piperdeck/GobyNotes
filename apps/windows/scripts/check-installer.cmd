@echo off
rem Checks installing, updating and uninstalling on the VM's desktop, with the packages of two versions (scripts\pack.cmd).
rem   scripts\check-installer.cmd <folder> <folder of a later version>
setlocal
set LOG=%~dp0..\build\installer.txt
if exist "%LOG%" del "%LOG%"
powershell -NoProfile -Command "$a = New-ScheduledTaskAction -Execute 'cmd.exe' -Argument '/c powershell -NoProfile -ExecutionPolicy Bypass -File \"%~dp0check-installer.ps1\" \"%~f1\" \"%~f2\" > \"%LOG%.tmp\" 2>&1 & move /y \"%LOG%.tmp\" \"%LOG%\"'; $p = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive; $s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -Priority 4; Register-ScheduledTask -TaskName 'Goby installer' -Action $a -Principal $p -Settings $s -Force | Start-ScheduledTask; for ($i = 0; $i -lt 240 -and -not (Test-Path '%LOG%'); $i++) { Start-Sleep -Milliseconds 500 }; Unregister-ScheduledTask -TaskName 'Goby installer' -Confirm:$false" || exit /b 1
type "%LOG%" || exit /b 1
findstr /c:"All passed." "%LOG%" >nul
exit /b %errorlevel%
