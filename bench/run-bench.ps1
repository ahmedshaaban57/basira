# Measures Basira against the current way of getting the same answers.
#
#   powershell -ExecutionPolicy Bypass -File bench\run-bench.ps1
#
# It makes read-only copies of harmless files in target\bench, reads them, and
# writes bench\results.json. No studied file is ever run. Close other programs
# first, and expect it to take an hour or more: capa is slow on large programs.
param(
    [int]$Runs = 3,
    # A run that takes longer is stopped and not repeated.
    [int]$LimitSeconds = 300,
    # Only files whose name contains this text, for a quick try.
    [string]$Only = '',
    # The Python that has the yara_x package. Default: the one beside capa.
    [string]$Python = '',
    [string]$Settings = '',
    [string]$Results = ''
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
if (-not $Settings) { $Settings = Join-Path $root 'basira.local.toml' }
if (-not $Results) { $Results = Join-Path $PSScriptRoot 'results.json' }
$work = Join-Path $root 'target\bench'
$copies = Join-Path $work 'files'
$noSignatures = Join-Path $work 'no-signatures'
New-Item -ItemType Directory -Force $copies, $noSignatures | Out-Null

# Runs a program in a Windows "job", which counts all its helper programs too.
# PeakJobMemoryUsed is the most memory they had reserved together at one moment.
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;

public class BenchResult { public double Ms; public double PeakMB; public int Exit; public bool TimedOut; }

public static class Bench {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct STARTUPINFO {
        public int cb; public string r1, desktop, title;
        public int x, y, w, h, cx, cy, fill, flags; public short show, r2; public IntPtr r3, stdIn, stdOut, stdErr;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct PROCESS_INFORMATION { public IntPtr process, thread; public int pid, tid; }
    [StructLayout(LayoutKind.Sequential)]
    struct SECURITY_ATTRIBUTES { public int length; public IntPtr descriptor; public int inherit; }
    [StructLayout(LayoutKind.Sequential)]
    struct LIMITS {
        public long processTime, jobTime; public uint flags; public UIntPtr minSet, maxSet;
        public uint activeLimit; public UIntPtr affinity; public uint priority, scheduling;
        public ulong io1, io2, io3, io4, io5, io6;
        public UIntPtr processMemory, jobMemory, peakProcess, peakJob;
    }
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool CreateProcessW(string app, System.Text.StringBuilder line, IntPtr a, IntPtr b, bool inherit,
        uint flags, IntPtr env, string dir, ref STARTUPINFO start, out PROCESS_INFORMATION info);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr CreateFileW(string name, uint access, uint share, ref SECURITY_ATTRIBUTES sa, uint how, uint attr, IntPtr t);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr CreateJobObjectW(IntPtr sa, string name);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool QueryInformationJobObject(IntPtr job, int kind, ref LIMITS info, int size, IntPtr got);
    [DllImport("kernel32.dll")] static extern bool TerminateJobObject(IntPtr job, uint code);
    [DllImport("kernel32.dll")] static extern uint ResumeThread(IntPtr thread);
    [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr handle, uint ms);
    [DllImport("kernel32.dll")] static extern bool GetExitCodeProcess(IntPtr process, out int code);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);

    static void Check(bool ok) { if (!ok) throw new Win32Exception(); }

    public static BenchResult Run(string line, string output, int limitMs) {
        var sa = new SECURITY_ATTRIBUTES { inherit = 1 };
        sa.length = Marshal.SizeOf(sa);
        IntPtr bad = new IntPtr(-1);
        IntPtr file = CreateFileW(output, 0x40000000, 3, ref sa, 2, 0x80, IntPtr.Zero);
        IntPtr errors = CreateFileW(output + ".err", 0x40000000, 3, ref sa, 2, 0x80, IntPtr.Zero);
        IntPtr nothing = CreateFileW("NUL", 0x80000000, 3, ref sa, 3, 0, IntPtr.Zero);
        Check(file != bad && errors != bad && nothing != bad);
        IntPtr job = CreateJobObjectW(IntPtr.Zero, null);
        var start = new STARTUPINFO { flags = 0x100, stdIn = nothing, stdOut = file, stdErr = errors };
        start.cb = Marshal.SizeOf(start);
        PROCESS_INFORMATION p;
        var result = new BenchResult();
        var clock = Stopwatch.StartNew();
        // Suspended first, so no helper program can start outside the job. No window.
        Check(CreateProcessW(null, new System.Text.StringBuilder(line), IntPtr.Zero, IntPtr.Zero, true,
            0x4 | 0x08000000, IntPtr.Zero, null, ref start, out p));
        Check(AssignProcessToJobObject(job, p.process));
        ResumeThread(p.thread);
        result.TimedOut = WaitForSingleObject(p.process, (uint)limitMs) != 0;
        result.Ms = clock.Elapsed.TotalMilliseconds;
        var limits = new LIMITS();
        Check(QueryInformationJobObject(job, 9, ref limits, Marshal.SizeOf(limits), IntPtr.Zero));
        result.PeakMB = limits.peakJob.ToUInt64() / 1048576.0;
        GetExitCodeProcess(p.process, out result.Exit);
        TerminateJobObject(job, 1);
        WaitForSingleObject(p.process, 5000);
        foreach (var h in new[] { p.thread, p.process, job, file, errors, nothing }) CloseHandle(h);
        return result;
    }
}
'@

# --- What to measure with

$local = Get-Content $Settings -Raw -Encoding utf8
function Get-Setting($name) {
    if ($local -match "(?m)^\s*$name\s*=\s*'([^']+)'") { $Matches[1] }
}
# One by one: a missing setting gives nothing, and would move the others in a list.
$diec = Get-Setting 'diec_path'
$capa = Get-Setting 'capa_path'
$capaRules = Get-Setting 'capa_rules'
$rea = Get-Setting 'rea_path'
if ($local -notmatch "(?m)^\s*rule_folders\s*=\s*\['([^']+)'") { throw "No rule folder in $Settings" }
$rules = $Matches[1]
if (-not $Python) { $Python = Join-Path (Split-Path $capa) 'python.exe' }
$basira = Join-Path $root 'target\release\basira.exe'

# The same settings, with the time limit of this test, and once without rules.
$tools = $local.Substring($local.IndexOf('[tools]'))
$limit = "[timeouts]`nnormal_seconds = $LimitSeconds`n`n"
$full, $bare = (Join-Path $work 'full.toml'), (Join-Path $work 'no-rules.toml')
[IO.File]::WriteAllText($full, "rule_folders = ['$rules']`n`n$limit$tools")
[IO.File]::WriteAllText($bare, "rule_folders = []`n`n$limit$tools")
$env:PYTHONUTF8 = '1'
$env:PYTHONDONTWRITEBYTECODE = '1'

$ways = [ordered]@{
    basira_no_rules = { param($f) "`"$basira`" scan --json --fast --config `"$bare`" `"$f`"" }
    basira_first    = { param($f) "`"$basira`" scan --json --fast --config `"$full`" `"$f`"" }
    diec            = { param($f) "`"$diec`" -j `"$f`"" }
    python_yara     = { param($f) "`"$Python`" `"$PSScriptRoot\yara_scan.py`" `"$rules`" `"$f`"" }
    rea             = { param($f) "cmd.exe /d /c `"`"$rea`" inspect-artifact `"$f`" --detail complete --json`"" }
    capa            = {
        param($f)
        if ($capaRules) { "`"$capa`" -j -q -r `"$capaRules`" -s `"$noSignatures`" `"$f`"" }
        # capa-x brings its own rules and signatures.
        else { "`"$capa`" -j -q -r `"$(Join-Path (Split-Path $capa) 'rules')`" `"$f`"" }
    }
    basira_full     = { param($f) "`"$basira`" scan --json --config `"$full`" `"$f`"" }
}

# --- What to measure

$system = Join-Path $env:SystemRoot 'System32'
$largest = Get-ChildItem $system -Filter *.dll -Force -ErrorAction SilentlyContinue |
    Where-Object Length -lt 100MB | Sort-Object Length -Descending | Select-Object -First 1
$sources = @(
    "$system\notepad.exe", "$system\cmd.exe", "$system\shell32.dll", $largest.FullName,
    (& py -3.13 -c 'import sys; print(sys.executable)'),
    "$env:LOCALAPPDATA\Programs\Obsidian\Obsidian.exe"
)
$apk = Get-ChildItem "$HOME\Downloads", "$HOME\Desktop", "$HOME\Documents" -Recurse -Filter *.apk -ErrorAction SilentlyContinue |
    Select-Object -First 1
if ($apk) { $sources += $apk.FullName }

$notes = @()
# What isn't on this computer is left out, with a note.
$programs = @{ diec = $diec; python_yara = $Python; rea = $rea; capa = $capa }
foreach ($way in @($programs.Keys)) {
    if (-not $programs[$way] -or -not (Test-Path $programs[$way])) {
        $ways.Remove($way)
        $notes += "$way was left out, because its program was not found: $($programs[$way])"
    }
}
if (-not $apk) { $notes += 'No .apk file was found on this laptop.' }
$files = foreach ($source in $sources) {
    if (-not (Test-Path $source)) { $notes += "$source is not installed."; continue }
    $copy = Join-Path $copies (Split-Path $source -Leaf)
    if (-not (Test-Path $copy)) {
        Copy-Item $source $copy
        Set-ItemProperty $copy IsReadOnly $true
    }
    $copy
}
# EICAR is the harmless text that every antivirus uses as a test alarm.
# It makes the antivirus show an alert, so a quick try with -Only leaves it out.
$eicar = Join-Path $copies 'eicar.txt'
if (-not $Only) { try {
    $text = 'X5O!P%@AP[4\PZX54(P^)7CC)7}$' + 'EICAR-STANDARD-ANTIVIRUS-TEST-FILE' + '!$H+H*'
    if (-not (Test-Path $eicar)) { [IO.File]::WriteAllText($eicar, $text) }
    Start-Sleep 5
    if ([IO.File]::ReadAllText($eicar) -ne $text) { throw 'changed' }
    $files = @($files) + $eicar
} catch {
    $notes += 'The antivirus blocked the EICAR test file, as it should, so nothing could read it.'
} }
if ($Only) { $files = @($files | Where-Object { $_ -like "*$Only*" }) }

function Get-Median($numbers) {
    $sorted = @($numbers | Sort-Object)
    $middle = [math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2) { $sorted[$middle] } else { ($sorted[$middle - 1] + $sorted[$middle]) / 2 }
}

# The first start of a program is slow, because the antivirus checks it. One start
# of each that doesn't count makes the runs comparable.
Write-Host 'Warming up...'
foreach ($way in $ways.Keys) {
    [void][Bench]::Run((& $ways[$way] "$copies\cmd.exe"), (Join-Path $work "$way.txt"), $LimitSeconds * 1000)
}

$rows = @()
foreach ($file in $files) {
    $name = Split-Path $file -Leaf
    # Read it once, so that no way pays for the first trip to the disk.
    [void][IO.File]::ReadAllBytes($file)
    foreach ($way in $ways.Keys) {
        $line = & $ways[$way] $file
        $output = Join-Path $work "$way.txt"
        $measured = @()
        for ($i = 0; $i -lt $Runs; $i++) {
            $measured += [Bench]::Run($line, $output, $LimitSeconds * 1000 + 30000 * ($way -eq 'basira_full'))
            if ($measured[-1].TimedOut) { break }
            if ($measured[-1].Ms -gt $LimitSeconds * 1000) { break }
        }
        $row = [ordered]@{
            file = $name; bytes = (Get-Item $file).Length; way = $way; runs = $measured.Count
            ms = [math]::Round((Get-Median $measured.Ms))
            fastest_ms = [math]::Round(($measured.Ms | Measure-Object -Minimum).Minimum)
            slowest_ms = [math]::Round(($measured.Ms | Measure-Object -Maximum).Maximum)
            peak_mb = [math]::Round(($measured.PeakMB | Measure-Object -Maximum).Maximum)
            exit = $measured[-1].Exit; timed_out = [bool]$measured[-1].TimedOut
        }
        $detail = ''
        if ($way -like 'basira*' -and -not $row.timed_out) {
            $report = Get-Content $output -Raw -Encoding utf8 | ConvertFrom-Json
            $row.tools = @($report.tools | ForEach-Object { "$($_.tool): $($_.status), $($_.elapsed_ms) ms" })
            $row.yara = "$($report.yara.status), $($report.yara.rules_loaded) rules, $($report.yara.matches.Count) matches"
            $detail = "$($row.yara) $($row.tools -join '; ')"
        }
        $rows += [pscustomobject]$row
        Write-Host ("{0,-20} {1,-16} {2,8} ms {3,6} MB exit {4} {5}{6}" -f $name, $way, $row.ms, $row.peak_mb, $row.exit,
            $(if ($row.timed_out) { 'STOPPED ' }), $detail)
        # Saved after each step, so a stop in the middle loses nothing.
        $cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name.Trim()
        $all = [ordered]@{
            date = (Get-Date -Format 'yyyy-MM-dd'); computer = $cpu; runs = $Runs; limit_seconds = $LimitSeconds
            notes = $notes; rows = $rows
        }
        [IO.File]::WriteAllText($Results, ($all | ConvertTo-Json -Depth 6))
    }
}
$notes | ForEach-Object { Write-Host "Note: $_" }
