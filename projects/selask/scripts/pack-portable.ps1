<#
.SYNOPSIS
    Package the SelAsk Windows x64 portable zip containing selask.exe and the portable marker file.
.DESCRIPTION
    Reads the version from src-tauri/tauri.conf.json, copies src-tauri/target/release/selask.exe,
    creates an empty `portable` marker file (keeping config, history, notes, pets, and WebView2
    cache inside `<exe_dir>/data/`), writes README-portable.txt, and outputs a zip archive under
    release-portable/.
#>
[CmdletBinding()]
param(
    [string]$OutDir = ""
)

$ErrorActionPreference = "Stop"

$projectRoot = Split-Path -Parent $PSScriptRoot
$tauriConfPath = Join-Path $projectRoot "src-tauri\tauri.conf.json"
$exePath = Join-Path $projectRoot "src-tauri\target\release\selask.exe"

if (-not (Test-Path -LiteralPath $tauriConfPath)) {
    throw "Missing tauri.conf.json at $tauriConfPath"
}
if (-not (Test-Path -LiteralPath $exePath)) {
    throw "Missing release binary at $exePath. Run 'tauri build' first."
}

$conf = Get-Content -LiteralPath $tauriConfPath -Raw -Encoding UTF8 | ConvertFrom-Json
$version = [string]$conf.version
if ([string]::IsNullOrWhiteSpace($version)) {
    throw "Could not read version from $tauriConfPath"
}

if ([string]::IsNullOrWhiteSpace($OutDir)) {
    $OutDir = Join-Path $projectRoot "release-portable"
}
if (-not (Test-Path -LiteralPath $OutDir)) {
    New-Item -ItemType Directory -Path $OutDir -Force | Out-Null
}

$bundleName = "SelAsk-portable"
$stageDir = Join-Path $OutDir $bundleName
$zipPath = Join-Path $OutDir "$bundleName.zip"

if (Test-Path -LiteralPath $stageDir) {
    Remove-Item -LiteralPath $stageDir -Recurse -Force
}
if (Test-Path -LiteralPath $zipPath) {
    Remove-Item -LiteralPath $zipPath -Force
}

New-Item -ItemType Directory -Path $stageDir -Force | Out-Null
Copy-Item -LiteralPath $exePath -Destination (Join-Path $stageDir "SelAsk.exe") -Force

# Empty marker file beside SelAsk.exe enables portable mode (<exe_dir>/data/).
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllBytes((Join-Path $stageDir "portable"), [byte[]]@())

$readmeTemplate = @'
SelAsk v__VERSION__ (Windows x64 便携免安装版)
==========================================

1. 请先将整个压缩包解压到可写目录，不要直接在压缩包内双击运行。
2. 保留同目录下的空文件 `portable`：
   - 全部配置（config.json）、归档历史（history-index.json）、自定义宠物与 WebView2 缓存
     均保存在本目录下的 `data/` 文件夹中，不会在宿主机 %LOCALAPPDATA% 留下缓存。
   - 默认归档目录为 `data/notes/`（可在设置中修改为任意本地文件夹，兼容 Obsidian）。
3. 换机迁移说明：
   - API Key 使用 Windows DPAPI 绑定当前电脑与当前用户加密；拷贝到新电脑后
     原有密文会被保留但无法解密，请在设置 -> API 协议中重新填入 Key 即可。
   - 拷贝到新电脑不会自动写入开机自启注册表，如需自启请在设置中手动开启。
4. 运行环境：Windows 10 / 11（64 位），需安装 Microsoft Edge WebView2 运行时。
   若系统缺失，首次启动会弹出引导提示打开微软官方下载页。
'@
$readmeText = ($readmeTemplate -replace "__VERSION__", $version) -replace "`r?`n", "`r`n"
[System.IO.File]::WriteAllText((Join-Path $stageDir "README-portable.txt"), $readmeText, $utf8NoBom)

Compress-Archive -Path $stageDir -DestinationPath $zipPath -CompressionLevel Optimal -Force

$exeSize = (Get-Item -LiteralPath (Join-Path $stageDir "SelAsk.exe")).Length
$zipSize = (Get-Item -LiteralPath $zipPath).Length
$zipHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash

Write-Output "PORTABLE_OK"
Write-Output "  version  : $version"
Write-Output "  stage    : $stageDir"
Write-Output "  zip      : $zipPath"
Write-Output "  exeBytes : $exeSize"
Write-Output "  zipBytes : $zipSize"
Write-Output "  sha256   : $zipHash"
