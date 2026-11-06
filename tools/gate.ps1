# The default gates every change passes before it merges: formatting, clippy and tests for the
# Rust workspace, the generated API types matching the Rust ones, and the web checks. Corpus
# surveys are heavier and run separately (`plumb survey`). `-Web:$false` skips the web checks,
# `-E2e` adds the Playwright suite.
param(
    [bool]$Web = $true,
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
# The API tests write web/src/api; any difference from the committed files is drift.
Step 'generated API types' { git diff --exit-code --stat -- web/src/api }
$untracked = git ls-files --others --exclude-standard -- web/src/api
if ($untracked) {
    Write-Host "FAILED: generated API types not committed: $untracked" -ForegroundColor Red
    exit 1
}

if ($Web) {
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
}
Write-Host 'All gates passed.' -ForegroundColor Green
