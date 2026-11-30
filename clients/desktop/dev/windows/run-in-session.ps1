# Runs a command in the signed-in desktop session, which an SSH session
# can't show windows in, as a scheduled task; returns at once.
param([Parameter(Mandatory)][string]$Command, [string]$Name = "FlaqSession")
$action = New-ScheduledTaskAction -Execute "powershell.exe" -Argument "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -Command $Command"
$principal = New-ScheduledTaskPrincipal -UserId (whoami) -LogonType Interactive -RunLevel Limited
Register-ScheduledTask -TaskName $Name -Action $action -Principal $principal -Force | Out-Null
Start-ScheduledTask -TaskName $Name
