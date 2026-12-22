# Releases a version: bumps it, moves Unreleased in CHANGELOG.md under it, checks, commits and
# tags, builds and pushes, then publishes roundtable.exe on GitLab and on the GitHub mirror, with
# the Android app if android/keystore.properties is there to sign it.
# If the tag exists already (a publish that failed halfway, or an old version checked out),
# it only builds and publishes what is missing.
#
#   scripts/release.ps1 0.5.0

param([Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Split-Path $PSScriptRoot)

$Tag = "v$Version"
$GitLab = 'gitlab.roste.org'
$Project = 'claude/voice-roundtable'
$GitHub = 'Darknetzz/voice-roundtable'
# Set CARGO_TARGET_DIR to release while the app is open: its exe cannot be replaced.
$Exe = "$($env:CARGO_TARGET_DIR ?? 'D:/Temp/rt')/release/roundtable.exe"
# The app updates itself from the file with this name (src/update.rs): do not rename it.
$Asset = "D:/Temp/rt/dist/roundtable-$Version-windows-x64.exe"
$App = "D:/Temp/rt/dist/roundtable-$Version-android.apk"
$Signed = Test-Path android/keystore.properties

function Write-Utf8($path, $text) { [IO.File]::WriteAllText((Resolve-Path $path), $text) }

# Whether a command succeeds, without stopping the script when it does not.
function Test-Command([scriptblock]$run) {
    $PSNativeCommandUseErrorActionPreference = $false
    & $run *> $null
    $LASTEXITCODE -eq 0
}

# The changelog section of a version, without its heading.
function Get-Notes {
    $log = Get-Content CHANGELOG.md -Raw
    $m = [regex]::Match($log, "(?ms)^## \[$([regex]::Escape($Version))\][^\n]*\n(.*?)(?=^## |^\[)")
    if (-not $m.Success) { throw "CHANGELOG.md has no section for $Version" }
    $m.Groups[1].Value.Trim()
}

if (git status --porcelain) { throw 'The working tree has changes: commit or stash them first' }
$tagged = git tag -l $Tag

if (-not $tagged) {
    if ((git branch --show-current) -ne 'dev') { throw 'Release from the dev branch' }

    # Version in the three manifests: the first `version` of each file is its package's.
    foreach ($f in 'Cargo.toml', 'tauri/Cargo.toml') {
        Write-Utf8 $f ([regex]::new('(?m)^version = "[^"]*"').Replace((Get-Content $f -Raw), "version = `"$Version`"", 1))
    }
    $f = 'tauri/tauri.conf.json'
    Write-Utf8 $f ([regex]::new('"version": "[^"]*"').Replace((Get-Content $f -Raw), "`"version`": `"$Version`"", 1))

    # Unreleased becomes this version; its compare link starts from this tag.
    $log = Get-Content CHANGELOG.md -Raw
    $m = [regex]::Match($log, '(?ms)^## \[Unreleased\]\s*\n(.*?)(?=^## |^\[)')
    # Its sections (### Added, ### Fixed, ...) go along, but not one left empty.
    $body = [regex]::Replace($m.Groups[1].Value, '(?m)^### [^\n]*\n\s*(?=^### |\z)', '').Trim()
    if (-not $m.Success -or $body -notmatch '(?m)^- ') { throw 'Nothing under Unreleased in CHANGELOG.md' }
    $date = Get-Date -Format 'yyyy-MM-dd'
    $log = $log.Remove($m.Index, $m.Length).Insert($m.Index, "## [Unreleased]`n`n## [$Version] - $date`n`n$body`n`n")
    $log = $log -replace '(?m)^\[Unreleased\]: .*$', "[Unreleased]: https://$GitLab/$Project/-/compare/$Tag...dev`n[$Version]: https://$GitLab/$Project/-/releases/$Tag"
    Write-Utf8 CHANGELOG.md $log

    cargo fmt --all --check
    cargo clippy --all-targets --workspace -- -D warnings
    cargo test --workspace
    node --test (Get-ChildItem scripts/ui-tests/*.test.js).FullName
    if ($Signed) { android/gradlew.bat -p android check }

    # Committed before the build, so the exe's build line names this commit, not the one before.
    git add Cargo.toml Cargo.lock tauri/Cargo.toml tauri/tauri.conf.json CHANGELOG.md
    git commit -m $Version -m 'Co-Authored-By: Claude Code <noreply@anthropic.com>'
    git tag -a $Tag -m $Version
} elseif ((git rev-parse HEAD) -ne (git rev-parse "$Tag^{commit}")) {
    throw "$Tag exists and is not checked out: check it out to publish it"
}

cargo build --release
New-Item -ItemType Directory -Force (Split-Path $Asset) | Out-Null
Copy-Item $Exe $Asset -Force
$assets = @($Asset)
if ($Signed) {
    android/gradlew.bat -p android assembleRelease
    Copy-Item android/app/build/outputs/apk/release/app-release.apk $App -Force
    $assets += $App
} else { Write-Warning 'No android/keystore.properties: this release goes out without the Android app' }

# Pushed once built: a failed build leaves the tag local, and running again pushes it. `main` moves
# up to the release.
if (-not (git ls-remote origin "refs/tags/$Tag")) { git push origin dev "${Tag}^{commit}:refs/heads/main" $Tag }

$notes = Join-Path $env:TEMP "roundtable-$Version-notes.md"
# src/update.rs leaves this line out of the notes it shows, by how it begins.
$intro = "Windows x64. Needs the models in ``models/`` and eSpeak NG on PATH: see the README's Build section."
Write-Utf8 (New-Item $notes -Force) "$(Get-Notes)`n`n$intro`n"

# GitLab: the release, with the exe uploaded to the project and linked.
$env:GITLAB_HOST = $GitLab
$has = glab api "projects/$($Project -replace '/', '%2F')/releases" | ConvertFrom-Json | Where-Object tag_name -eq $Tag
if ($has) { Write-Host "GitLab release $Tag exists" }
else { glab release create $Tag -R $Project --name $Version --notes-file $notes @assets }

# GitHub: wait for the mirror to carry the tag, nudging it once.
if (Test-Command { gh release view $Tag -R $GitHub }) { Write-Host "GitHub release $Tag exists"; exit }
$mirror = glab api "projects/$($Project -replace '/', '%2F')/remote_mirrors" | ConvertFrom-Json | Where-Object url -like '*github.com*'
if ($mirror) { glab api -X POST "projects/$($Project -replace '/', '%2F')/remote_mirrors/$($mirror.id)/sync" | Out-Null }
$deadline = (Get-Date).AddMinutes(10)
while ($true) {
    if (Test-Command { gh api "repos/$GitHub/git/ref/tags/$Tag" }) { break }
    if ((Get-Date) -gt $deadline) { throw "$Tag has not reached GitHub after 10 minutes: run this again later" }
    Start-Sleep 20
}
gh release create $Tag -R $GitHub --verify-tag --title $Version --notes-file $notes @assets
