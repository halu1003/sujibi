# Run in PowerShell 7 on Windows x64 with MSVC C++ build tools and Rust.
[CmdletBinding()]
param([string]$Destination = "$env:LOCALAPPDATA\Sujibi", [string]$Fixtures, [switch]$Quality = $true)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$cache = "$env:LOCALAPPDATA\SujibiBuild"
if (Test-Path "$cache\cargo\bin\cargo.exe") {
    $env:CARGO_HOME = "$cache\cargo"
    $env:RUSTUP_HOME = "$cache\rustup"
    $env:PATH = "$env:CARGO_HOME\bin;$env:PATH"
}
$env:CARGO_TARGET_DIR = "$cache\target"
$env:CARGO_BUILD_JOBS = '2'
$models = Join-Path $Destination 'models'
New-Item -ItemType Directory -Force $models,$cache | Out-Null

function Get-CheckedFile([string]$url, [string]$file, [string]$sha) {
    if ((Test-Path -LiteralPath $file) -and (Get-FileHash -LiteralPath $file).Hash -eq $sha) {return}
    curl.exe -fsSL --retry 5 --retry-delay 3 $url -o "$file.part"
    if ($LASTEXITCODE -or (Get-FileHash -LiteralPath "$file.part").Hash -ne $sha) {
        throw "Could not verify $file"
    }
    Move-Item -Force -LiteralPath "$file.part" -Destination $file
}

$repo = 'https://github.com/k2-fsa/sherpa-onnx/releases/download'
if ($Quality) {
    function Install-QualityModel([string]$package, [string]$hash, [string]$subdir, [string[]]$files) {
        $folder = Join-Path $models $subdir
        $bundle = Join-Path $cache "quality\$package.tar.bz2"
        New-Item -ItemType Directory -Force (Split-Path $bundle),$folder | Out-Null
        Get-CheckedFile "$repo/asr-models/$package.tar.bz2" $bundle $hash
        $members = foreach ($item in $files) { "$package/$item" }
        tar.exe -xf $bundle -C $folder --strip-components=1 @members
        if ($LASTEXITCODE) {throw "Could not extract $package"}
        foreach ($name in $files) {
            if (!(Test-Path -LiteralPath (Join-Path $folder $name))) {throw "Missing $name"}
        }
    }
    Install-QualityModel 'sherpa-onnx-paraformer-zh-2023-09-14' '9C49FD9C6FB63DE8E18C1054CF3D100F804741B7E608E187923CD8FF09FA9F03' 'paraformer' @('model.int8.onnx','tokens.txt')
    Install-QualityModel 'sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25' '393F8A14E2F5FB96746AAAB342997A40641001FBD5BF9592A080A8329178EE96' 'qwen' @('conv_frontend.onnx','encoder.int8.onnx','decoder.int8.onnx','tokenizer/vocab.json','tokenizer/merges.txt','tokenizer/tokenizer_config.json')
}
$voice = 'https://huggingface.co/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17/resolve/main'
Get-CheckedFile "$voice/model.int8.onnx" "$models\model.int8.onnx" 'C71F0CE00BEC95B07744E116345E33D8CBBE08CEF896382CF907BF4B51A2CD51'
Get-CheckedFile "$voice/tokens.txt" "$models\tokens.txt" 'F449EB28DC567533D7FA59BE34E2ABCA8784F771850C78A47FB731A31429A1DC'
Get-CheckedFile "$repo/asr-models/silero_vad.onnx" "$models\silero_vad.onnx" '9E2449E1087496D8D4CABA907F23E0BD3F78D91FA552479BB9C23AC09CBB1FD6'
$archive='sherpa-onnx-v2.0.4-win-x64-shared-MT-Release-lib'
Get-CheckedFile "$repo/v2.0.4/$archive.tar.bz2" "$cache\$archive.tar.bz2" '895A0160132486804490370626028FC97EAC9C2FA3FCF6284B838EBBE4D15050'
tar.exe -xf "$cache\$archive.tar.bz2" -C $cache
if ($LASTEXITCODE) {throw 'Could not extract sherpa-onnx'}
$lib="$cache\$archive\lib"
$cfg="$cache\link.toml"
@"
[target.x86_64-pc-windows-msvc.sherpa-onnx]
rustc-link-lib = ["dylib=sherpa-onnx-c-api"]
rustc-link-search = ['native=$lib']
"@ | Set-Content -Encoding utf8NoBOM $cfg
cargo build --locked --config $cfg --release
if ($LASTEXITCODE) {throw 'Build failed'}
# Keep the correct ONNX Runtime next to the test runner too.
$testBin = cargo test --bin sujibi --locked --release --config $cfg --no-run --message-format=json |
    ForEach-Object {$_ | ConvertFrom-Json} | Where-Object executable
if ($LASTEXITCODE -or !$testBin) {throw 'Test build failed'}
Copy-Item "$lib\*.dll" (Split-Path $testBin.executable)
$extra = @()
if ($Fixtures) {
    $env:SUJIBI_FIXTURES = (Resolve-Path $Fixtures).Path
    $env:SUJIBI_MODELS = $models
    $extra = @('--include-ignored','--nocapture','--test-threads=1')
}
cargo test --bin sujibi --locked --release --config $cfg -- @extra
if ($LASTEXITCODE) {throw 'Tests failed'}
if ($Quality) {
    cargo test --bin review --locked --release --config $cfg
    if ($LASTEXITCODE) {throw 'Review tests failed'}
    Copy-Item "$env:CARGO_TARGET_DIR\release\review.exe" "$Destination\複核錄音.exe"
}
Copy-Item "$lib\*.dll" $Destination
Copy-Item "$env:CARGO_TARGET_DIR\release\sujibi.exe" "$Destination\速記筆.exe"
Write-Output "$Destination\速記筆.exe"
