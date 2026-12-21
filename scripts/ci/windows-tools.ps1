# Installs what the build needs and the Windows runner lacks: CMake, Ninja, LLVM and the Vulkan SDK.
# They stay on the runner, so this does nothing the next time. Rust, the MSVC build tools and
# Chocolatey are there already.

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

# The folders `.cargo/config.toml` names.
$Vulkan = '1.4.363.0'
$VulkanSha = '94a82d378f7a5e3e54c9db7d2fb7016af136e14ac0a18dbf0f2f67a36352d141'
$Sdk = "C:/VulkanSDK/$Vulkan"
$Llvm = 'C:/Program Files/LLVM/bin'

$env:PATH += ';C:\Program Files\CMake\bin;C:\ProgramData\chocolatey\bin'

function Install-Package($name, $version) {
    Write-Host "Installing $name $version"
    # 3010: done, with a restart asked for that the build does not need.
    $PSNativeCommandUseErrorActionPreference = $false
    # force: a pipeline cancelled in the middle leaves a package that counts as installed.
    choco install $name --version $version -y --no-progress --force
    if ($LASTEXITCODE -notin 0, 3010) { throw "$name could not be installed ($LASTEXITCODE)" }
}

if (-not (Get-Command cmake -ErrorAction Ignore)) { Install-Package cmake 4.5.2 }
if (-not (Get-Command ninja -ErrorAction Ignore)) { Install-Package ninja 1.13.2 }
if (-not (Test-Path "$Llvm/libclang.dll")) { Install-Package llvm 23.1.3 }

if (-not (Test-Path "$Sdk/Bin/glslc.exe") -or -not (Test-Path "$Sdk/Lib/vulkan-1.lib")) {
    Write-Host "Installing the Vulkan SDK $Vulkan"
    # The installer wants an empty folder: this one was broken off.
    if (Test-Path $Sdk) { Remove-Item $Sdk -Recurse -Force }
    $setup = Join-Path $env:TEMP "vulkansdk-$Vulkan.exe"
    curl.exe -fsSL -o $setup "https://sdk.lunarg.com/sdk/download/$Vulkan/windows/vulkansdk-windows-X64-$Vulkan.exe"
    if ((Get-FileHash $setup -Algorithm SHA256).Hash -ne $VulkanSha) { throw 'The Vulkan SDK is not the file that was expected' }
    # copy_only: the files alone, nothing in the registry or the system's PATH.
    $run = Start-Process $setup -Wait -PassThru -ArgumentList '--root', $Sdk, '--accept-licenses', '--default-answer', '--confirm-command', 'install', 'copy_only=1'
    Remove-Item $setup
    if ($run.ExitCode) { throw "The Vulkan SDK could not be installed ($($run.ExitCode))" }
}

foreach ($file in "$Llvm/libclang.dll", "$Sdk/Bin/glslc.exe", "$Sdk/Lib/vulkan-1.lib") {
    if (-not (Test-Path $file)) { throw "$file is missing" }
}
cmake --version | Select-Object -First 1
ninja --version
