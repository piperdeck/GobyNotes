@echo off
rem Runs the live checks on the VM's desktop, in the signed-in session, since one started over SSH has none.
setlocal
set EXE=%~dp0..\build\bin\Goby.Checks\Release\net10.0-windows\Goby.Checks.exe
set LOG=%~dp0..\build\live.txt
if exist "%LOG%" del "%LOG%"
rem (Through PowerShell, since schtasks can't make one that runs on battery.)
powershell -NoProfile -Command "$a = New-ScheduledTaskAction -Execute '%EXE%' -Argument 'live \"%LOG%\"'; $p = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive; $s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries; Register-ScheduledTask -TaskName 'Goby WPF live' -Action $a -Principal $p -Settings $s -Force | Start-ScheduledTask" || exit /b 1
for /l %%i in (1,1,25) do (
    if exist "%LOG%" goto done
    ping -n 2 127.0.0.1 >nul
)
echo Nothing after 25 seconds: is anyone signed in to the VM's desktop?
:done
schtasks /delete /tn "Goby WPF live" /f >nul
type "%LOG%"
