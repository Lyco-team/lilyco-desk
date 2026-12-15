$ErrorActionPreference = "Stop"
$version = (Select-String -Path Cargo.toml -Pattern '^version = "([^"]+)"').Matches[0].Groups[1].Value
$msi = "Lilyco-Desk-$version-windows-x86_64.msi"
dotnet tool install --tool-path .wix wix --version 5.0.2
if ($LASTEXITCODE) {exit $LASTEXITCODE}
.\.wix\wix.exe build packaging/windows.wxs -arch x64 -d "Version=$version" -d "Root=$($PWD.Path)" -wx -o $msi
if ($LASTEXITCODE) {exit $LASTEXITCODE}

# 校验 exe 内嵌图标/版本资源与 Cargo.toml 一致（build.rs 生成）
$vi = (Get-Item "target\release\lilyco-desk.exe").VersionInfo
Write-Host "exe FileVersion=$($vi.FileVersion) ProductVersion=$($vi.ProductVersion) 期望=$version"
if ($vi.FileVersion -notlike "$version*" -or $vi.ProductVersion -notlike "$version*") {
  throw "exe 版本资源与 Cargo.toml 不一致: $version"
}

# 校验 install.ps1 语法与关键字
$errors = $null
[System.Management.Automation.Language.Parser]::ParseFile("install/install.ps1", [ref]$null, [ref]$errors) | Out-Null
if ($errors.Count -gt 0) { $errors | ForEach-Object { Write-Error $_.Message }; exit 1 }
Write-Host "install.ps1 语法 OK"

$result = Start-Process msiexec.exe -ArgumentList "/i $msi /qn /norestart" -PassThru -Wait
if ($result.ExitCode -ne 0) { throw "MSI install failed $($result.ExitCode)" }
$root = "$env:ProgramFiles\Lilyco Desk"
if (!(Test-Path "$root\dist\index.html")) { throw "Missing frontend" }
if (!(Test-Path "$root\desk-overlay.exe")) { throw "Missing overlay sidecar" }
# perMachine MSI 的快捷方式落在公共开始菜单 / 公共桌面；同时兼容用户目录（install.ps1 会补用户桌面）
function Find-Shortcut([string]$filter) {
  foreach ($dir in @([Environment]::GetFolderPath("CommonPrograms"), [Environment]::GetFolderPath("Programs"), [Environment]::GetFolderPath("CommonDesktopDirectory"), [Environment]::GetFolderPath("Desktop"))) {
    if ($dir -and (Test-Path $dir)) {
      $hit = Get-ChildItem $dir -Filter $filter -ErrorAction SilentlyContinue | Select-Object -First 1
      if ($hit) { return $hit }
    }
  }
  return $null
}
$menu = Find-Shortcut "Lilyco Desk.lnk"
if (!$menu) { throw "Missing Start Menu shortcut" }
$desktop = Find-Shortcut "Lilyco Desk.lnk"
if (!$desktop) { throw "Missing Desktop shortcut" }
$p = Start-Process "$root\lilyco-desk.exe" -PassThru
try {
  Start-Sleep -Seconds 8
  $p.Refresh()
  if ($p.HasExited -or $p.MainWindowHandle.ToInt64() -eq 0) { throw "Lilyco Desk window not found" }
  $conn = Get-NetTCPConnection -OwningProcess $p.Id -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1
  if (!$conn) { throw "Lilyco Desk loopback port not found" }
  $port = $conn.LocalPort
  $body = '{"operator_id":"char_002_amiya","ui_url":"http://127.0.0.1:' + $port + '"}'
  $resp = Invoke-WebRequest -UseBasicParsing -Uri "http://127.0.0.1:$port/api/pet/overlay/launch" -Method Post -ContentType "application/json" -Body $body -TimeoutSec 10
  if ($resp.StatusCode -ne 200) { throw "Overlay launch failed $($resp.StatusCode)" }
  Start-Sleep -Seconds 3
  $sidecar = Get-Process -Name "desk-overlay" -ErrorAction SilentlyContinue
  if (!$sidecar) { throw "desk-overlay sidecar did not stay running" }
  $sidecar | Stop-Process -Force
} finally {
  if (!$p.HasExited) { $p.Kill(); $p.WaitForExit() }
  $result = Start-Process msiexec.exe -ArgumentList "/x $msi /qn /norestart" -PassThru -Wait
  if ($result.ExitCode -ne 0) { throw "Uninstall failed" }
}
