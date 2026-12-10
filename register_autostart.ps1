param(
    [switch]$Unregister
)

$TaskName = "HideoutWarriorBot"
$RepoDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$Launcher = Join-Path $RepoDir "run_bot.bat"

if ($Unregister) {
    Unregister-ScheduledTask -TaskName $TaskName -Confirm:$false -ErrorAction SilentlyContinue
    Write-Host "Unregistered scheduled task '$TaskName'."
    exit 0
}

if (-not (Test-Path $Launcher)) {
    Write-Error "Could not find $Launcher"
    exit 1
}

$Action = New-ScheduledTaskAction -Execute "cmd.exe" -Argument "/c `"$Launcher`"" -WorkingDirectory $RepoDir
$Trigger = New-ScheduledTaskTrigger -AtLogOn
$Settings = New-ScheduledTaskSettingsSet `
    -AllowStartIfOnBatteries `
    -DontStopIfGoingOnBatteries `
    -RestartCount 3 `
    -RestartInterval (New-TimeSpan -Minutes 1) `
    -ExecutionTimeLimit (New-TimeSpan -Days 0)

Register-ScheduledTask `
    -TaskName $TaskName `
    -Action $Action `
    -Trigger $Trigger `
    -Settings $Settings `
    -Description "Auto-start Hideout Warrior Discord Market Scanner Bot on logon" `
    -Force | Out-Null

Write-Host "Registered '$TaskName' to start automatically at logon."
Write-Host "Start it now with: Start-ScheduledTask -TaskName '$TaskName'"
Write-Host "Remove it later with: .\register_autostart.ps1 -Unregister"
