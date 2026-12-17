# Builds tauri/ui/vendor/codemirror.js: CodeMirror 6 as one file, from the versions pinned in
# scripts/editor/package.json. The app's own build has no Node; run this by hand after
# changing a version there (check npm first) or what scripts/editor/entry.js exports, and
# commit the output. Needs Node and npm.
$ErrorActionPreference = "Stop"
Push-Location (Join-Path $PSScriptRoot "editor")
try {
    npm ci --no-audit --no-fund
    if ($LASTEXITCODE) { throw "npm ci failed" }
    $versions = (Get-Content package.json -Raw | ConvertFrom-Json).dependencies
    $banner = "/* CodeMirror $($versions.codemirror) (view $($versions.'@codemirror/view'), state $($versions.'@codemirror/state')), MIT licence, https://codemirror.net. Built by scripts/editor.ps1: do not edit. */"
    npx esbuild entry.js --bundle --format=iife --global-name=CM --minify --legal-comments=none `
        --target=chrome120 "--banner:js=$banner" --outfile=../../tauri/ui/vendor/codemirror.js
    if ($LASTEXITCODE) { throw "esbuild failed" }
}
finally {
    Pop-Location
}
