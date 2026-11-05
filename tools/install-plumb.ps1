# Builds plumb and installs it as ~/.cargo/bin/plumb.exe while MCP sessions run it: a running
# exe can't be replaced on Windows but can be renamed, so the old copy moves aside. Then the
# daemon stops; the next MCP request starts the new build, and each session's proxy tells its
# client that the tool list changed.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

cargo build --release -p plumb-cli
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$bin = Join-Path $env:USERPROFILE '.cargo\bin'
$installed = Join-Path $bin 'plumb.exe'
# Copies set aside by earlier updates, once no session runs them.
Get-ChildItem $bin -Filter 'plumb-old-*.exe' | ForEach-Object {
    try { Remove-Item $_.FullName -ErrorAction Stop } catch { }
}
if (Test-Path $installed) {
    Rename-Item $installed ('plumb-old-{0}.exe' -f (Get-Date -Format 'yyyyMMddHHmmss'))
}
Copy-Item 'target\release\plumb.exe' $installed

& $installed daemon stop
Write-Host "Installed $installed"
