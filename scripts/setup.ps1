# Gets a fresh copy of Basira ready to build. Run it once:
# powershell -ExecutionPolicy Bypass -File scripts\setup.ps1
# It downloads about 130 MB of Rust packages into vendor and about 60 MB of
# screen tools into node_modules. It installs nothing on the computer itself.
$root = Split-Path $PSScriptRoot
$missing = @()
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    $missing += 'Rust, with the C++ build tools it asks for: https://rustup.rs'
}
if (-not (Get-Command npm.cmd -ErrorAction SilentlyContinue)) {
    $missing += 'Node.js 22 or newer: https://nodejs.org'
}
if ($missing) {
    Write-Host "Install these first, then open a new PowerShell window and run this again:"
    $missing | ForEach-Object { Write-Host " - $_" }
    exit 1
}
if (-not (Test-Path "$root\vendor")) {
    # From another folder, because .cargo\config.toml in this one turns the network off.
    Push-Location $env:TEMP
    cargo vendor --quiet --locked --manifest-path "$root\Cargo.toml" "$root\vendor" | Out-Null
    $code = $LASTEXITCODE
    Pop-Location
    if ($code -ne 0) {
        if (Test-Path "$root\vendor") { Remove-Item "$root\vendor" -Recurse -Force }
        Write-Host 'The Rust packages could not be downloaded. Are you online? Run this again.'
        exit 1
    }
}
Push-Location $root
npm.cmd ci --no-audit --no-fund
$code = $LASTEXITCODE
Pop-Location
if ($code -ne 0) {
    Write-Host 'The screen tools could not be downloaded. Are you online? Run this again.'
    exit 1
}
Write-Host 'Ready. The next step is in README.md, under "Commands": cargo build --release.'
exit 0
