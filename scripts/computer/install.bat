@echo off
rem Runs once, as the last step of putting Windows on the pretend computer.
mkdir C:\try
copy /y C:\OEM\listen.ps1 C:\try\listen.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "$do = New-ScheduledTaskAction -Execute powershell.exe -Argument '-NoProfile -ExecutionPolicy Bypass -File C:\try\listen.ps1'; $when = (New-ScheduledTaskTrigger -AtStartup), (New-ScheduledTaskTrigger -Once -At (Get-Date) -RepetitionInterval (New-TimeSpan -Minutes 1)); $how = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit 0 -MultipleInstances IgnoreNew; Register-ScheduledTask -Force -TaskName listen -Action $do -Trigger $when -Settings $how -User SYSTEM -RunLevel Highest; Start-ScheduledTask listen"
