# Lilyco Desk 一键安装（Windows PowerShell）
#
#   irm https://github.com/Lyco-team/lilyco-desk/releases/latest/download/install.ps1 | iex
#   .\install.ps1 -Version v0.1.0          # 指定版本
#   .\install.ps1 -Uninstall               # 卸载（保留 %APPDATA%\lilyco-desk 数据）
#
# 做的事：下载对应 Release 资产（MSI）→ SHA256 校验 → msiexec 静默安装到
#         %ProgramFiles%\Lilyco Desk → 确保开始菜单与桌面快捷方式存在。
param(
  [string]$Version = "",
  [string]$BaseUrl = "",
  [switch]$Uninstall
)

$ErrorActionPreference = "Stop"
$repo = "Lyco-team/lilyco-desk"
$appName = "Lilyco Desk"
$exeName = "lilyco-desk.exe"
$dest = Join-Path $env:ProgramFiles $appName
$exe = Join-Path $dest $exeName

function Get-ShortcutDirs {
  @(
    [Environment]::GetFolderPath("CommonPrograms"),
    [Environment]::GetFolderPath("Programs"),
    [Environment]::GetFolderPath("CommonDesktopDirectory"),
    [Environment]::GetFolderPath("Desktop")
  ) | Where-Object { $_ -and (Test-Path $_) }
}

function Remove-Shortcuts {
  foreach ($dir in Get-ShortcutDirs) {
    foreach ($name in @($appName, "LilycoDesk")) {
      $lnkPath = Join-Path $dir "$name.lnk"
      if (Test-Path $lnkPath) { Remove-Item $lnkPath -Force -ErrorAction SilentlyContinue }
    }
  }
}

if ($Uninstall) {
  $msi = Get-ChildItem -Path $dest -Filter "Lilyco-Desk-*-windows-x86_64.msi" -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($msi) {
    $result = Start-Process msiexec.exe -ArgumentList "/x `"$($msi.FullName)`" /qn /norestart" -PassThru -Wait
    if ($result.ExitCode -ne 0) { throw "卸载失败（msiexec 退出码 $($result.ExitCode)）" }
  } elseif (Test-Path $dest) {
    Remove-Item $dest -Recurse -Force
  }
  Remove-Shortcuts
  Write-Host "✓ 已卸载 $appName（数据与配置未动）"
  exit 0
}

if (-not $Version) {
  $rel = Invoke-RestMethod "https://api.github.com/repos/$repo/releases/latest"
  $Version = $rel.tag_name
}
$ver = $Version.TrimStart("v")
$base = if ($BaseUrl) { $BaseUrl.TrimEnd("/") } else { "https://github.com/$repo/releases/download/$Version" }
$pkg = "Lilyco-Desk-$ver-windows-x86_64.msi"

function Fetch-File([string]$src, [string]$out) {
  if (Test-Path -LiteralPath $src) {
    Copy-Item -LiteralPath $src $out -Force
  } else {
    Invoke-WebRequest $src -OutFile $out
  }
}

$tmp = Join-Path $env:TEMP "lilyco-install-$(Get-Random)"
New-Item -ItemType Directory -Force -Path $tmp | Out-Null

Write-Host "→ 版本 $Version，下载 $pkg"
Fetch-File "$base/$pkg" (Join-Path $tmp $pkg)
Fetch-File "$base/SHA256SUMS" (Join-Path $tmp "SHA256SUMS")

$want = Get-Content (Join-Path $tmp "SHA256SUMS") |
  Where-Object { $_ -match "\s\*?$([regex]::Escape($pkg))$" } |
  ForEach-Object { ($_ -split '\s+')[0] } |
  Select-Object -First 1
if (-not $want) { throw "SHA256SUMS 里没有 $pkg" }
$got = (Get-FileHash (Join-Path $tmp $pkg) -Algorithm SHA256).Hash.ToLower()
if ($got -ne $want.ToLower()) { throw "SHA256 校验失败（期望 $want，实际 $got）" }
Write-Host "✓ SHA256 校验通过"

$msiPath = Join-Path $tmp $pkg
$log = Join-Path $tmp "install.log"
$result = Start-Process msiexec.exe -ArgumentList "/i `"$msiPath`" /qn /norestart /l*v `"$log`"" -PassThru -Wait
if ($result.ExitCode -ne 0) {
  Get-Content $log -Tail 40 -ErrorAction SilentlyContinue | Write-Host
  throw "MSI 安装失败（msiexec 退出码 $($result.ExitCode)）"
}
if (-not (Test-Path $exe)) { throw "安装后没有找到 $exe" }
# MSI 已装到 %ProgramFiles%；把安装包副本留在程序目录，方便 install.ps1 -Uninstall 定位
Copy-Item $msiPath (Join-Path $dest $pkg) -Force

# MSI 自带开始菜单与公共桌面快捷方式；仅当公共桌面没有快捷方式时，再补一份到当前用户桌面
$commonDesktop = [Environment]::GetFolderPath("CommonDesktopDirectory")
$hasDesktop = (Test-Path (Join-Path $commonDesktop "$appName.lnk")) -or (Test-Path (Join-Path ([Environment]::GetFolderPath("Desktop")) "$appName.lnk"))
if (-not $hasDesktop) {
  $ws = New-Object -ComObject WScript.Shell
  $desktop = [Environment]::GetFolderPath("Desktop")
  if (Test-Path $desktop) {
    $saved = $false
    foreach ($name in @("Lilyco Desk", "LilycoDesk")) {
      $lnkPath = Join-Path $desktop "$name.lnk"
      try {
        $lnk = $ws.CreateShortcut($lnkPath)
        $lnk.TargetPath = $exe
        $lnk.WorkingDirectory = $dest
        $lnk.IconLocation = "$exe,0"
        $lnk.Description = "Lilyco Desk - Desktop Companion"
        $lnk.Save()
        $saved = $true
        break
      } catch {
        Remove-Item $lnkPath -Force -ErrorAction SilentlyContinue
      }
    }
    if (-not $saved) { throw "无法在 $desktop 创建快捷方式" }
  }
}

Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
Write-Host "✓ 已安装到 $dest"
Write-Host "  开始菜单与桌面已创建「$appName」快捷方式；卸载运行：install.ps1 -Uninstall"
