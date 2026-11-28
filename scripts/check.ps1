param(
    [ValidateSet('Check', 'Lint', 'Test', 'UiCheck', 'Audit', 'RequireRelease')]
    [string]$Task = 'Check'
)

$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)

function Invoke-Checked {
    param([string]$Command, [string[]]$Arguments)

    & $Command @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "$Command $($Arguments -join ' ') falhou com código $LASTEXITCODE."
    }
}

$hasRust = Test-Path -LiteralPath Cargo.toml -PathType Leaf
$hasUi = Test-Path -LiteralPath ui/package.json -PathType Leaf
$hasTauri = Test-Path -LiteralPath src-tauri/tauri.conf.json -PathType Leaf

if ($hasRust -ne (Test-Path -LiteralPath Cargo.lock -PathType Leaf)) {
    throw 'O workspace Rust exige Cargo.toml e Cargo.lock na raiz.'
}
if (-not $hasRust -and (Get-ChildItem -Path 'crates/*/Cargo.toml', 'src-tauri/Cargo.toml' -File -ErrorAction SilentlyContinue)) {
    throw 'Os crates do app exigem um Cargo.toml de workspace na raiz.'
}
if ($hasUi -ne (Test-Path -LiteralPath ui/package-lock.json -PathType Leaf)) {
    throw 'A UI exige ui/package.json e ui/package-lock.json.'
}
if ($hasTauri -and (-not $hasRust -or -not $hasUi)) {
    throw 'A configuração Tauri exige o workspace Rust e a UI com seus lockfiles.'
}

if ($Task -eq 'RequireRelease') {
    if (-not $hasTauri -or -not (Test-Path -LiteralPath src-tauri/Cargo.toml -PathType Leaf)) {
        throw 'O release exige o crate em src-tauri, tauri.conf.json e o projeto completo.'
    }
    foreach ($file in 'LICENSE', 'THIRD_PARTY_LICENSES.txt') {
        if (-not (Test-Path -LiteralPath $file -PathType Leaf) -or
            [string]::IsNullOrWhiteSpace((Get-Content -LiteralPath $file -Raw))) {
            throw "O release exige o arquivo $file preenchido."
        }
    }
    return
}

if ($Task -in 'Check', 'UiCheck' -or ($hasTauri -and $Task -in 'Lint', 'Test')) {
    if ($hasUi) {
        Invoke-Checked npm.cmd @('--prefix', 'ui', 'ci', '--ignore-scripts', '--no-audit', '--no-fund')
        if ($Task -in 'Check', 'UiCheck') {
            Invoke-Checked npm.cmd @('--prefix', 'ui', 'run', 'lint')
            Invoke-Checked npm.cmd @('--prefix', 'ui', 'run', 'format:check')
            Invoke-Checked npm.cmd @('--prefix', 'ui', 'run', 'typecheck')
        }
        Invoke-Checked npm.cmd @('--prefix', 'ui', 'run', 'build')
    } else {
        Write-Host 'UI pendente. As checagens começam com ui/package.json e ui/package-lock.json.'
    }
}

if ($Task -in 'Check', 'Lint', 'Test') {
    if ($hasRust) {
        if ($Task -in 'Check', 'Lint') {
            Invoke-Checked cargo @('fmt', '--all', '--', '--check')
            Invoke-Checked cargo @('clippy', '--workspace', '--all-targets', '--locked', '--', '-D', 'warnings')
        }
        if ($Task -in 'Check', 'Test') {
            Invoke-Checked cargo @('test', '--workspace', '--locked')
        }
    } else {
        Write-Host 'Rust pendente. As checagens começam com Cargo.toml e Cargo.lock.'
    }
}

if ($Task -eq 'Audit') {
    if ($hasRust) {
        Invoke-Checked cargo @('audit')
        Invoke-Checked cargo @('deny', '--locked', 'check')
    }
    if ($hasUi) {
        Invoke-Checked npm.cmd @('--prefix', 'ui', 'audit', '--audit-level=high')
    }
    if (-not $hasRust -and -not $hasUi) {
        Write-Host 'Auditoria pendente. Nenhum lockfile de dependências do app existe ainda.'
    }
}
