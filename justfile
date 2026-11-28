set windows-shell := ["powershell.exe", "-NoProfile", "-Command"]

check:
    & ./scripts/check.ps1 Check

lint:
    & ./scripts/check.ps1 Lint

test:
    & ./scripts/check.ps1 Test

ui-check:
    & ./scripts/check.ps1 UiCheck

audit:
    & ./scripts/check.ps1 Audit
