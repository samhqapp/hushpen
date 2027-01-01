# The Vulkan headers and shader compiler (glslc) that the model workers are built with.
# Copies the free SDK into a folder: no window, no registry entry, no administrator.
param([string]$Root = "$env:RUNNER_TEMP\vulkan-sdk")
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$version = "1.4.321.1"
$sha256 = "baaa4f7ca11ed3d82aa1c102b21208915485bbaa473068c763daa425cca468bd"
$setup = Join-Path $env:TEMP "vulkansdk-windows-X64-$version.exe"
$url = "https://sdk.lunarg.com/sdk/download/$version/windows/vulkansdk-windows-X64-$version.exe"
curl.exe --fail --silent --show-error --location --retry 3 -o $setup $url
if ($LASTEXITCODE -ne 0) { throw "cannot download the Vulkan SDK" }
if ((Get-FileHash $setup -Algorithm SHA256).Hash -ne $sha256) { throw "the Vulkan SDK has the wrong SHA-256" }
$arguments = "--root", "`"$Root`"", "--accept-licenses", "--default-answer", "--confirm-command", "install", "copy_only=1"
$process = Start-Process $setup -ArgumentList $arguments -Wait -PassThru -WindowStyle Hidden
Remove-Item $setup
if ($process.ExitCode -ne 0) { throw "the Vulkan SDK setup ended with $($process.ExitCode)" }
& "$Root\Bin\glslc.exe" --version
if ($LASTEXITCODE -ne 0) { throw "glslc does not run" }
if ($env:GITHUB_ENV) {
    "VULKAN_SDK=$Root" >> $env:GITHUB_ENV
    "$Root\Bin" >> $env:GITHUB_PATH
    # The shader tool builds in a folder so deep that MSBuild passes its 260 character path limit.
    "CMAKE_GENERATOR=Ninja" >> $env:GITHUB_ENV
}
