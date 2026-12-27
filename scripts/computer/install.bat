@echo off
rem Runs once, as the last step of putting Windows on the pretend computer.
mkdir C:\try
copy /y C:\OEM\listen.ps1 C:\try\listen.ps1
schtasks /create /f /tn listen /sc onstart /ru SYSTEM /rl highest /tr "powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\try\listen.ps1"
schtasks /run /tn listen
