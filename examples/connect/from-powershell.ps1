# Asks Basira about a file and shows the main points.
param([Parameter(Mandatory)][string]$File, [string]$Basira)
# Windows PowerShell only knows its own folder after the line above.
if (-not $Basira) { $Basira = Join-Path $PSScriptRoot "..\..\target\release\basira.exe" }
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$answer = & $Basira scan $File --fast --json | Out-String | ConvertFrom-Json
if ($answer.error) { Write-Host "Basira could not do it: $($answer.error)"; exit 1 }
Write-Host "$($answer.file.name): $($answer.identity.description)"
Write-Host "Score: $($answer.score.value) of 100, $($answer.score.level)"
$answer.score.reasons | ForEach-Object { Write-Host "  +$($_.points) $($_.text)" }
