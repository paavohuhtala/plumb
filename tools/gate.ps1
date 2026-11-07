# The default gates every change passes before it merges: formatting, clippy and tests for the
# Rust workspace, clippy for the 32-bit debugger plugin, the generated API types matching the Rust
# ones, and the web and VS Code extension checks. Corpus surveys are heavier and run separately (`plumb survey`). `-NoWeb`
# skips the web and extension checks, `-E2e` adds the Playwright suite.
param(
    [switch]$NoWeb,
    [switch]$E2e
)
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

function Step($name, [scriptblock]$run) {
    Write-Host "== $name"
    & $run
    if ($LASTEXITCODE -ne 0) {
        Write-Host "FAILED: $name" -ForegroundColor Red
        exit $LASTEXITCODE
    }
}

Step 'cargo fmt' { cargo fmt --check }
Step 'cargo clippy' { cargo clippy --workspace --all-targets --quiet -- -D warnings }
Step 'cargo test' { cargo test --workspace --quiet }
# The debugger plugin builds only for 32-bit Windows; on the host it is just its testable parts.
if ((rustup target list --installed) -contains 'i686-pc-windows-msvc') {
    Step 'cargo clippy (plugin, i686)' {
        cargo clippy -p plumb-debugger --target i686-pc-windows-msvc --quiet -- -D warnings
    }
} else {
    Write-Host 'SKIPPED: plugin clippy; install the target with rustup target add i686-pc-windows-msvc' -ForegroundColor Yellow
}
# The API tests write web/src/api; any difference from the committed files is drift.
Step 'generated API types' { git diff --exit-code --stat -- web/src/api }
$untracked = git ls-files --others --exclude-standard -- web/src/api
if ($untracked) {
    Write-Host "FAILED: generated API types not committed: $untracked" -ForegroundColor Red
    exit 1
}

if (-not $NoWeb) {
    Push-Location web
    try {
        Step 'pnpm typecheck' { pnpm typecheck }
        Step 'pnpm lint' { pnpm lint }
        Step 'pnpm fmt:check' { pnpm fmt:check }
        Step 'pnpm test' { pnpm test }
        if ($E2e) { Step 'pnpm test:e2e' { pnpm test:e2e } }
    } finally {
        Pop-Location
    }
    Push-Location editors/vscode
    try {
        Step 'vscode pnpm install' { pnpm install --frozen-lockfile --silent }
        Step 'vscode pnpm check' { pnpm check }
    } finally {
        Pop-Location
    }
}
Write-Host 'All gates passed.' -ForegroundColor Green
