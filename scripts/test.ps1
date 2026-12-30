# Runs every Basira test. Works offline.
# powershell -ExecutionPolicy Bypass -File scripts\test.ps1
$root = Split-Path $PSScriptRoot
Set-Location $root
$failed = @()
function Invoke-Step($name, [scriptblock]$step) {
    Write-Host "`n=== $name"
    & $step
    if ($LASTEXITCODE -ne 0) { $script:failed += $name }
}
# The Rust test programs for the Python part need Python's own DLL.
$env:PYO3_PYTHON = (& py -3.13 -c "import sys; print(sys.executable)")
$env:PATH = "$(Split-Path $env:PYO3_PYTHON);$env:PATH"

Invoke-Step 'App screen build' { npm.cmd run build -w app }
Invoke-Step 'App screen tests' { npm.cmd test -w app }
Invoke-Step 'Rust format check' { cargo fmt --all --check }
Invoke-Step 'Rust warnings check' { cargo clippy --workspace --all-targets --locked -- -D warnings }
Invoke-Step 'Rust tests' { cargo test --workspace --locked }
Invoke-Step 'Small Basira from the book' { cargo test --offline --manifest-path how-we-make\mini-basira\Cargo.toml --target-dir target\mini }
Invoke-Step 'Node addon build' { npm.cmd run build -w crates/node }
Invoke-Step 'Node addon tests' { npm.cmd test -w crates/node }
Invoke-Step 'Python wheel build' {
    if (Test-Path dist) { Remove-Item dist -Recurse -Force }
    & $env:PYO3_PYTHON -m maturin build --release --locked --manifest-path crates\python\Cargo.toml --out dist
}
Invoke-Step 'Python tests' {
    $venv = Join-Path $env:TEMP "basira-venv-$PID"
    & $env:PYO3_PYTHON -m venv $venv
    & "$venv\Scripts\python.exe" -m pip install --quiet --disable-pip-version-check --no-index (Get-ChildItem dist\*.whl).FullName
    if ($LASTEXITCODE -eq 0) { & "$venv\Scripts\python.exe" -m unittest discover -s crates\python\tests }
    $code = $LASTEXITCODE
    Remove-Item $venv -Recurse -Force
    $global:LASTEXITCODE = $code
}

if ($failed) { Write-Host "`nFAILED: $($failed -join ', ')"; exit 1 }
Write-Host "`nAll steps passed."
exit 0
