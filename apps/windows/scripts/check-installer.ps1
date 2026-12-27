# Installs what scripts\pack.cmd made, updates it, and uninstalls it, checking the notes are left alone. Needs the VM's
# desktop (scripts\check-installer.cmd runs it there). It takes over the goby: links and the Start menu shortcut, and then
# removes them, so run scripts\install.cmd afterwards.
#   check-installer.ps1 <arm64 | x64> <folder of a version> <of a later one> <of one later still>
param($Arch, $First, $Next, $Last)
$ErrorActionPreference = 'Stop'
$Dir = "$env:LOCALAPPDATA\app.gobynotes.windows"; $Exe = "$Dir\current\Goby.exe"
$Trial = "$env:TEMP\goby-installer-check"; $Real = "$env:LOCALAPPDATA\Goby"
function Check($what, $ok) { if (-not $ok) { throw "FAIL  $what" }; "ok    $what" }
function Until($what, [scriptblock]$is) { for ($i = 0; $i -lt 80; $i++) { if (& $is) { return "ok    $what" }; Start-Sleep -Milliseconds 250 }; throw "FAIL  $what" }
function Running { @(Get-Process Goby -ErrorAction SilentlyContinue | Where-Object Path -eq $Exe) }
function Version { ([xml](Get-Content "$Dir\current\sq.version")).package.metadata.version }
function Hashes($of) { (Get-ChildItem $of -Recurse -File -ErrorAction SilentlyContinue | Sort-Object FullName | ForEach-Object { "$($_.FullName) $((Get-FileHash $_.FullName).Hash)" }) -join "`n" }
function Link { (Get-ItemProperty 'HKCU:\Software\Classes\goby\shell\open\command' -ErrorAction SilentlyContinue).'(default)' }
function Fetched($from) { Test-Path "$Dir\packages\$((Get-ChildItem "$from\*-$Arch-full.nupkg").Name)" }
function Quit { if (Running) { & $Exe quit | Out-Null }; Until 'it quits' { -not (Running) } }

# Never over a copy somebody uses.
if (Test-Path $Dir) { 'Goby is installed here already; nothing was done.'; exit 1 }
try {
    if (Test-Path $Trial) { Remove-Item $Trial -Recurse -Force }
    New-Item -ItemType Directory $Trial, "$Trial\feed" | Out-Null
    $before = Hashes "$Real\Notes"
    $env:GOBY_NOTES_DIR = "$Trial\notes"; $env:GOBY_UPDATES = "$Trial\feed"

    Start-Process (Get-ChildItem "$First\*-$Arch-Setup.exe").FullName '--silent' -Wait
    Check 'it installs' (Test-Path $Exe)
    $old = Version
    Check 'links open in it' ((Link) -eq "`"$Exe`" `"%1`"")
    Check "it's in the Start menu" (Test-Path "$([Environment]::GetFolderPath('Programs'))\Goby.lnk")

    & $Exe new
    Until 'it starts, with nothing in the feed' { Running }
    Until 'a note is kept' { Get-ChildItem "$Trial\notes" -Recurse -File -ErrorAction SilentlyContinue }
    Start-Sleep 2; Quit
    $notes = Hashes "$Trial\notes\docs"
    Check 'there are notes to compare' $notes

    Copy-Item "$Next\*" "$Trial\feed"
    & $Exe
    Until 'an update is fetched while it runs' { Fetched $Next }
    Check "it isn't put in under a running copy" ((Version) -eq $old)
    # As Restart to Update Goby in the tray menu.
    & $Exe update
    Until 'it goes in' { (Test-Path "$Dir\current\sq.version") -and (Version) -ne $old }
    Until 'and Goby starts again, once' { (Running).Count -eq 1 }
    Start-Sleep 2; Quit

    $old = Version
    Copy-Item "$Last\*" "$Trial\feed" -Force
    & $Exe
    Until 'the next one is fetched' { Fetched $Last }
    Quit
    & $Exe
    Until 'it goes in when Goby starts' { (Test-Path "$Dir\current\sq.version") -and (Version) -ne $old }
    Until 'and Goby starts, once' { (Running).Count -eq 1 }
    Start-Sleep 2; Quit
    Check 'links still open in it' ((Link) -eq "`"$Exe`" `"%1`"")
    Check 'the notes came through' ((Hashes "$Trial\notes\docs") -eq $notes)

    Start-Process "$Dir\Update.exe" '--uninstall --silent' -Wait
    Until 'it uninstalls' { -not (Test-Path $Exe) }
    Check 'its links go' (-not (Link))
    Check 'its notes stay' ((Hashes "$Trial\notes\docs") -eq $notes)
    Check 'so do the real ones' ((Hashes "$Real\Notes") -eq $before)
    'All passed.'
} catch {
    "$_"
    # (Its own copy: there was none before.)
    Running | Stop-Process -Force
    if (Test-Path "$Dir\Update.exe") { Start-Process "$Dir\Update.exe" '--uninstall --silent' -Wait }
    exit 1
}
