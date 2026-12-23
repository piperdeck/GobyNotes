# Asks the Goby installed beside this script to close its window (so it saves), leaving any other goby.exe alone.
# install.cmd copies it into the install folder and runs it through the "Goby quit" scheduled task.
Get-Process goby -ErrorAction SilentlyContinue | Where-Object Path -eq (Join-Path $PSScriptRoot 'goby.exe') |
    ForEach-Object { $_.CloseMainWindow() | Out-Null }
