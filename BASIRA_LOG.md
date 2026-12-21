# Basira log

## Phase 0, setup (2026-12-22)

**Built:** Rust workspace (core, cli, node, python, app/src-tauri), React app, one small test per part, `scripts/test.ps1`, offline builds through `vendor/`.

**Tests:** `scripts/test.ps1` passed every step, 6 tests passed, 0 failed (core 1, cli 1, studio Rust 1, studio screen 1, Node 1, Python 1). The first run took about 20 minutes because everything compiled from scratch.

**Downloads:** 123.7 MB Rust packages, 54.4 MB npm packages, about 39 MB Rust package index. Ahmed approved up to 350 MB.

**Choices made**
- One npm install at the root covers `app` and `crates/node` (npm workspaces).
- `reqwest` uses `ring` for HTTPS, not `aws-lc`, so no extra build tools are needed.
- The Python wheel is a package `basira` with a native part `basira._native`, so its files don't clash with `basira.exe`.
- Shell and opener plugins are included, but the app window has no permission to use them.
- `upstream-pr/` (REA pull request notes that were already here) is untouched and excluded through `.git/info/exclude`.
- `lief` is off by default. Its build fetches a prebuilt library, so turning it on needs a download yes.

**Known points**
- Cargo prints "unused dependency" warnings. Those packages are for later phases.
- Tauri brings in five MPL-2.0 Rust packages, and Vite uses `lightningcss` (MPL-2.0) as a build tool. All are used unchanged.
- `diec.exe --version` printed nothing (file version 4.0.0.0). Look at this in phase 2.
- The desktop window has not been opened yet; only its build and tests ran.
