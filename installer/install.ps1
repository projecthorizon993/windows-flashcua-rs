param(
  [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "FlashCUA"),
  [string]$ExeSource = ""
)

$ErrorActionPreference = "Stop"

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$repoRoot = Split-Path -Parent $scriptDir

if (-not $ExeSource) {
  $candidates = @(
    (Join-Path $scriptDir "windows-flashcua-rs.exe"),
    (Join-Path $repoRoot "windows-flashcua-rs.exe"),
    (Join-Path $repoRoot "target\release\windows-flashcua-rs.exe")
  )
  foreach ($c in $candidates) {
    if (Test-Path -LiteralPath $c) { $ExeSource = $c; break }
  }
}

if (-not $ExeSource -or -not (Test-Path -LiteralPath $ExeSource)) {
  throw "windows-flashcua-rs.exe not found. Download the release zip or run FlashCUA-Setup-x64.exe."
}

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
$destExe = Join-Path $InstallDir "windows-flashcua-rs.exe"
Copy-Item -LiteralPath $ExeSource -Destination $destExe -Force

# Install Antigravity skill
$skillSrc = Join-Path $repoRoot "skill\SKILL.md"
if (-not (Test-Path -LiteralPath $skillSrc)) {
  $skillSrc = Join-Path $scriptDir "SKILL.md"
}
if (Test-Path -LiteralPath $skillSrc) {
  $skillDstDir = Join-Path $env:USERPROFILE ".agents\skills\windows-flashcua"
  New-Item -ItemType Directory -Force -Path $skillDstDir | Out-Null
  Copy-Item -LiteralPath $skillSrc -Destination (Join-Path $skillDstDir "SKILL.md") -Force
}

# Register in Antigravity MCP config files without overwriting existing servers
$exeSlash = $destExe -replace '\\', '/'
$configPaths = @(
  (Join-Path $env:USERPROFILE ".gemini\config\mcp_config.json"),
  (Join-Path $env:USERPROFILE ".gemini\antigravity\mcp_config.json")
)

foreach ($cfgPath in $configPaths) {
  $cfgDir = Split-Path -Parent $cfgPath
  if (-not (Test-Path -LiteralPath $cfgDir)) {
    New-Item -ItemType Directory -Force -Path $cfgDir | Out-Null
  }
  if (Test-Path -LiteralPath $cfgPath) {
    $cfg = Get-Content -LiteralPath $cfgPath -Raw | ConvertFrom-Json
  } else {
    $cfg = [PSCustomObject]@{ mcpServers = [PSCustomObject]@{} }
  }
  if (-not $cfg.PSObject.Properties["mcpServers"]) {
    $cfg | Add-Member -NotePropertyName "mcpServers" -NotePropertyValue ([PSCustomObject]@{})
  }
  $entry = [PSCustomObject]@{
    command = $exeSlash
    args    = @()
  }
  if ($cfg.mcpServers.PSObject.Properties["windows-flashcua"]) {
    $cfg.mcpServers."windows-flashcua" = $entry
  } else {
    $cfg.mcpServers | Add-Member -NotePropertyName "windows-flashcua" -NotePropertyValue $entry
  }
  $cfg | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath $cfgPath -Encoding UTF8
}

Write-Host "Installed windows-flashcua-rs to $destExe" -ForegroundColor Green
Write-Host "Registered MCP server 'windows-flashcua' and installed skill. Restart Antigravity to load it." -ForegroundColor Cyan
