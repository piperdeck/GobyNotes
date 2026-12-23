@echo off
rem Runs the live checks on the VM's desktop, in the signed-in session, since one started over SSH has none.
setlocal
set EXE=%~dp0..\build\bin\Goby.Checks\Release\net10.0-windows\Goby.Checks.exe
set LOG=%~dp0..\build\live.txt
if exist "%LOG%" del "%LOG%"
schtasks /create /tn "Goby WPF live" /tr "\"%EXE%\" live \"%LOG%\"" /sc once /st 00:00 /it /f >nul 2>&1 || exit /b 1
schtasks /run /tn "Goby WPF live" >nul || exit /b 1
for /l %%i in (1,1,40) do (
    if exist "%LOG%" goto done
    ping -n 2 127.0.0.1 >nul
)
echo Nothing after 40 seconds: is anyone signed in to the VM's desktop?
:done
schtasks /delete /tn "Goby WPF live" /f >nul
type "%LOG%"
