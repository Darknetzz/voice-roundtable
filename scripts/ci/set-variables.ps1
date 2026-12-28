# Gives GitLab CI what it needs to publish `dev-rolling`: the key of the Android app, from
# android/keystore.properties, and two tokens, asked for here. Run by hand, once, and again
# when a token expires. Nothing is printed, and no value is on a command line.
#
# GitHub: https://github.com/settings/personal-access-tokens/new, fine-grained, for the repository
# Darknetzz/voice-roundtable alone, with Contents: Read and write.
# origin: https://gitlab.roste.org/claude/voice-roundtable/-/settings/access_tokens, Developer, api and write_repository.

$ErrorActionPreference = 'Stop'
Set-Location (Split-Path (Split-Path $PSScriptRoot))
$env:GITLAB_HOST = 'gitlab.kriss.li'
$Variables = 'projects/kriss%2Fvoice-roundtable/variables'

function Set-CiVariable($key, $value, $masked = $true) {
    if (-not $value) { throw "$key has no value" }
    # raw: a $ in a password is not the start of a variable's name.
    $body = @{ key = $key; value = $value; masked = $masked; protected = $true; raw = $true } | ConvertTo-Json
    glab api "$Variables/$key" *> $null
    $to = $LASTEXITCODE -eq 0 ? @('PUT', "$Variables/$key") : @('POST', $Variables)
    $body | glab api -X $to[0] $to[1] --input - -H 'Content-Type: application/json' *> $null
    if ($LASTEXITCODE) { throw "$key could not be set" }
    Write-Host "$key is set"
}

# As Java reads the file: a backslash escapes what follows it.
$key = @{}
foreach ($line in Get-Content android/keystore.properties) {
    if ($line -match '^\s*(\w+)\s*[=:]\s*(.*)$') { $key[$Matches[1]] = $Matches[2] -replace '\\(.)', '$1' }
}
$store = [IO.Path]::GetFullPath($key.storeFile, (Resolve-Path android))
function Read-Token($of) {
    [Net.NetworkCredential]::new('', (Read-Host "$of token (Enter to leave it as it is)" -AsSecureString)).Password
}
$github = Read-Token 'GitHub'
$origin = Read-Token 'gitlab.roste.org'

Set-CiVariable ANDROID_KEYSTORE_B64 ([Convert]::ToBase64String([IO.File]::ReadAllBytes($store)))
Set-CiVariable ANDROID_KEYSTORE_PASSWORD $key.storePassword
Set-CiVariable ANDROID_KEY_ALIAS $key.keyAlias $false
Set-CiVariable ANDROID_KEY_PASSWORD $key.keyPassword
if ($github) { Set-CiVariable GH_TOKEN $github.Trim() }
if ($origin) { Set-CiVariable ORIGIN_TOKEN $origin.Trim() }
