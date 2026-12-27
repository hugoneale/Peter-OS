"""What does Windows itself do when its shell is something else?"""
import sys, time
from computer import Computer

c = Computer(sys.argv[1], sys.argv[2], sys.argv[2])
c.wait_until_on(3600)
USER = r"""
$sid = (Get-LocalUser grandpa -ErrorAction SilentlyContinue).SID.Value
$wl = "Registry::HKEY_USERS\$sid\Software\Microsoft\Windows NT\CurrentVersion\Winlogon"
function AsUser($exe, $arg) {
  $a = if ($arg) { New-ScheduledTaskAction -Execute $exe -Argument $arg } else { New-ScheduledTaskAction -Execute $exe }
  Register-ScheduledTask -Force -TaskName asuser -Action $a -Principal (New-ScheduledTaskPrincipal -UserId grandpa -LogonType Interactive) | Out-Null
  Start-ScheduledTask asuser
}
function Seen { Get-CimInstance Win32_Process | ? { $_.SessionId -ne 0 } | % { "$($_.Name)[$($_.ProcessId)<$($_.ParentProcessId)] $($_.CommandLine)" } | ? { $_ -notmatch '^(csrss|winlogon|dwm|fontdrvhost|LogonUI)' } }
"""
def ask(s, t=180):
    out = c.ask(USER + s, t); print(out, flush=True); return out
def step(name): print(f"\n===== {name}", flush=True)
def sign_in(shell, wait=45):
    ask(f"Set-ItemProperty $wl Shell '{shell}'" if shell else "Remove-ItemProperty $wl Shell -ErrorAction SilentlyContinue")
    c.restart(); time.sleep(wait)

step("which Windows")
ask("(Get-CimInstance Win32_OperatingSystem | select Caption,Version,BuildNumber | Out-String); Get-MpComputerStatus | select AMServiceEnabled,RealTimeProtectionEnabled; (gp 'HKLM:\\Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon') | select Shell,Userinit,AutoRestartShell")
step("an ordinary user")
ask(r"""
New-LocalUser grandpa -Password (ConvertTo-SecureString 'Garden-1940' -AsPlainText -Force) -PasswordNeverExpires | Out-Null
Add-LocalGroupMember -SID S-1-5-32-545 -Member grandpa
$w='HKLM:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon'
Set-ItemProperty $w AutoAdminLogon 1; Set-ItemProperty $w DefaultUserName grandpa; Set-ItemProperty $w DefaultPassword 'Garden-1940'; Remove-ItemProperty $w AutoLogonCount -ErrorAction SilentlyContinue
reg add 'HKLM\Software\Policies\Microsoft\Windows\OOBE' /v DisablePrivacyExperience /t REG_DWORD /d 1 /f
powercfg /change monitor-timeout-ac 0; powercfg /change standby-timeout-ac 0""")
c.restart(); time.sleep(120)
ask("Seen"); c.picture("normal")

step("1. the shell is a file that is not there")
sign_in(r'"C:\nowhere\Companion.exe"'); ask("Seen"); c.picture("1-missing")

step("2. the shell is killed, and again; then it closes by itself with 0")
sign_in("notepad.exe"); ask("Seen"); c.picture("2-shell")
for n in (1, 2):
    ask("Get-Process notepad | Stop-Process -Force; sleep 8; Seen"); c.picture(f"2-killed-{n}")
ask("Get-Process notepad | % { $_.CloseMainWindow() }")
c.key("alt", "f4"); time.sleep(8); ask("Seen"); c.picture("2-closed")

GO = r'%SystemRoot%\System32\conhost.exe --headless %SystemRoot%\System32\cmd.exe /d /c "if exist C:\nowhere\x.exe (start C:\nowhere\x.exe) else (reg delete ""HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon"" /v Shell /f & start explorer.exe)"'
step("3. hidden command, falls back to explorer")
sign_in(GO.replace("%SystemRoot%", r"C:\Windows").replace("'", "''")); ask("Seen; (gp $wl).Shell"); c.picture("3-hidden-command")
time.sleep(20); c.key("meta_l"); time.sleep(5); c.picture("3-start-menu")

step("4. a command that stays and waits")
sign_in(r'C:\Windows\System32\conhost.exe --headless C:\Windows\System32\cmd.exe /d /c "for /l %i in (1,1,3) do (notepad.exe)"'); ask("Seen"); c.picture("4-loop")
ask("Get-Process notepad | Stop-Process -Force; sleep 5; Seen")
step("4b. kill the guard's cmd")
ask("Get-Process cmd | Stop-Process -Force; sleep 8; Seen")
sign_in(r'C:\Windows\System32\cmd.exe /d /c "notepad.exe"'); ask("Seen"); c.picture("4-plain-cmd")

step("5. what works without the desktop")
sign_in(r'C:\Windows\System32\cmd.exe /k')
ask("Seen"); c.picture("5-cmd")
for name, exe, arg in [("settings", r"C:\Windows\explorer.exe", "ms-settings:network-wifi"), ("settings2", "cmd.exe", "/c start ms-settings:display"), ("magnify", "magnify.exe", ""), ("osk", "osk.exe", ""), ("narrator", "narrator.exe", ""),
                       ("edge", "cmd.exe", "/c start msedge https://example.com"), ("folder", r"C:\Windows\explorer.exe", r"/select,C:\Windows\notepad.exe"), ("openas", "cmd.exe", r"/c echo x>%TEMP%\x.zzz & start %TEMP%\x.zzz"),
                       ("control", "control.exe", ""), ("taskmgr", "cmd.exe", "/c start taskmgr"),
                       ("toast", "powershell.exe", r"-WindowStyle Hidden -Command [Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime]>$null;$x=[Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent(1);$x.GetElementsByTagName('text')[0].AppendChild($x.CreateTextNode('Hello toast'))>$null;[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Microsoft.WindowsTerminal_8wekyb3d8bbwe!App').Show([Windows.UI.Notifications.ToastNotification]::new($x))")]:
    ask(f"AsUser '{exe}' '{arg.replace(chr(39), chr(39)*2)}'"); time.sleep(14); c.picture(f"5-{name}")
    ask("Seen | ? { $_ -notmatch 'cmd.exe /k|conhost' } | % { $_.Substring(0,[Math]::Min(170,$_.Length)) }; Get-Process Narrator,osk,Magnify,SystemSettings,msedge,explorer,OpenWith,control,Taskmgr,mmc -ErrorAction SilentlyContinue | Stop-Process -Force")
c.key("volumeup"); time.sleep(1); c.picture("5-volume-key")
c.key("meta_l", "equal"); time.sleep(6); c.picture("5-win-plus"); ask("Seen | sls Magnify")
c.key("meta_l", "ctrl", "ret"); time.sleep(8); ask("Seen | sls Narrator")
c.key("ctrl", "alt", "delete"); time.sleep(6); c.picture("5-ctrl-alt-del"); c.key("esc")
step("5b. explorer started again by hand once the setting is gone")
ask("Get-Process Narrator,Magnify -ErrorAction SilentlyContinue | Stop-Process -Force; Remove-ItemProperty $wl Shell; AsUser 'C:\\Windows\\explorer.exe' ''"); time.sleep(40); ask("Seen"); c.picture("5-explorer-back")
c.key("meta_l"); time.sleep(6); c.picture("5-explorer-start")

step("6. safe mode")
ask("bcdedit /set '{current}' safeboot minimal; Set-Service listen -ErrorAction SilentlyContinue; Set-ItemProperty $wl Shell 'notepad.exe'; schtasks /query /tn listen")
c.asks.put("shutdown /r /f /t 1"); time.sleep(150); c.picture("6-safe-mode"); time.sleep(30); c.picture("6-safe-mode-later")
print("done")
