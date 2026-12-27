# Build and exercise the installer with a mock SDK. Never ship the mock assembly.
$ErrorActionPreference = 'Stop'
$compiler = "$env:SystemRoot\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
# The .NET Framework compiler treats forward slashes as option delimiters.
$mock = (Resolve-Path -LiteralPath '.\tests\PhaseOneMock.cs').Path
$test = (Resolve-Path -LiteralPath '.\tests\WindowsTest.cs').Path
$work = Join-Path $env:RUNNER_TEMP 'commons bridge'
$package = Join-Path $work 'package'
New-Item -Type Directory -Force -Path $package,dist | Out-Null
Copy-Item plugins/windows/CommonsUploader.cs,plugins/windows/Install.cmd,plugins/windows/manifest.xml,target/release/commons-uploader.exe,README.md,screenshot.jpg,LICENSE -Destination $package
& $compiler /nologo /warnaserror /target:library "/out:$work\PhaseOne.Plugin.dll" $mock
if ($LASTEXITCODE) { throw 'Mock SDK compilation failed.' }
& $compiler /nologo /warnaserror "/reference:$work\PhaseOne.Plugin.dll" "/out:$work\test.exe" "$package\CommonsUploader.cs" $test
if ($LASTEXITCODE) { throw 'Bridge compilation failed.' }
& "$work\test.exe"
if ($LASTEXITCODE) { throw 'Bridge test failed.' }
$env:LOCALAPPDATA = $work
$env:CI = 'true'
& "$package\Install.cmd" "$work\PhaseOne.Plugin.dll"
if ($LASTEXITCODE -or !(Test-Path "$work\CaptureOne\Plugins\org.vitaly.commons\CommonsUploader.dll")) {
    throw 'Plugin installer test failed.'
}
Compress-Archive "$package\*" dist/Commons-Uploader-Windows.zip -Force
