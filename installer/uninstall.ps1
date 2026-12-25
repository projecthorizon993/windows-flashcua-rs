param(
  [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "FlashCUA")
)

$ErrorActionPreference = "Stop"

$configPaths = @(
  (Join-Path $env:USERPROFILE ".gemini\config\mcp_config.json"),
  (Join-Path $env:USERPROFILE ".gemini\antigravity\mcp_config.json")
)

foreach ($cfgPath in $configPaths) {
  if (Test-Path -LiteralPath $cfgPath) {
    $cfg = Get-Content -LiteralPath $cfgPath -Raw | ConvertFrom-Json
    if ($cfg.PSObject.Properties["mcpServers"] -and $cfg.mcpServers.PSObject.Properties["windows-flashcua"]) {
      $cfg.mcpServers.PSObject.Properties.Remove("windows-flashcua")
      $cfg | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath $cfgPath -Encoding UTF8
    }
  }
}

if (Test-Path -LiteralPath $InstallDir) {
  Remove-Item -LiteralPath $InstallDir -Recurse -Force
}

Write-Host "Uninstalled windows-flashcua-rs and removed MCP config entry." -ForegroundColor Yellow
