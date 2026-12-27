"""Starts a whole pretend computer with Companion instead of the Windows desktop,
then breaks it in every way that could leave somebody at an empty screen.

    python3 try-instead.py home|pro WORK FILES

FILES holds old.exe and new.exe, built as in try-updates.py, and a folder `site`
with version 0.99.0 published and signed in it.
"""
import functools, http.server, pathlib, sys, threading, time
from computer import Computer

EDITION, WORK, FILES = sys.argv[1], sys.argv[2], pathlib.Path(sys.argv[3]).resolve()
HERE = r"""
$sid = (Get-LocalUser grandpa -ErrorAction SilentlyContinue).SID.Value
$wl = "Registry::HKEY_USERS\$sid\Software\Microsoft\Windows NT\CurrentVersion\Winlogon"
$local = 'C:\Users\grandpa\AppData\Local'
$data = "$local\CompanionDesktop"
$folder = "$local\Programs\Companion Desktop"
$exe = "$folder\CompanionDesktop.exe"
function AsUser($program, $words) {
  $do = if ($words) { New-ScheduledTaskAction -Execute $program -Argument $words } else { New-ScheduledTaskAction -Execute $program }
  $always = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -ExecutionTimeLimit 0
  Register-ScheduledTask -Force -TaskName asuser -Action $do -Settings $always -Principal (New-ScheduledTaskPrincipal -UserId grandpa -LogonType Interactive) | Out-Null
  Start-ScheduledTask asuser
}
function Mine { Get-CimInstance Win32_Process | ? { $_.SessionId -ne 0 } }
function Screens { @(Mine | ? { $_.CommandLine -match '--screen' }) }
function Watchers { @(Mine | ? { $_.Name -like 'CompanionDesktop*' -and $_.CommandLine -notmatch '--screen|--stop|--start-|--save|--uninstall' }) }
# Explorer only makes this helper window's process its own once the taskbar is there.
function Desktop { @(Mine | ? { $_.Name -eq 'explorer.exe' }).Count -gt 0 }
function Shell { "$((Get-ItemProperty $wl -ErrorAction SilentlyContinue).Shell)" }
"""
c = Computer(EDITION, WORK, FILES)
failed = []


def ask(script, seconds=180):
    return c.ask(HERE + script, seconds)


def yes(script):
    return ask(f"if ({script}) {{ 'yes' }} else {{ 'no' }}").endswith("yes")


def check(what, script, seconds=90):
    """Waits for something to be so. The rest is still tried if it never is."""
    end = time.time() + seconds
    while not (good := yes(script)) and time.time() < end:
        time.sleep(3)
    print(("ok      " if good else "FAILED  ") + what, flush=True)
    c.picture(f"{len(list(c.pictures.iterdir())):02} {what[:60]}{'' if good else ' FAILED'}")
    if not good:
        failed.append(what)
        print(ask("Shell; Mine | % { \"$($_.Name)[$($_.ProcessId)<$($_.ParentProcessId)] $($_.CommandLine)\" }; Get-Content (Get-ChildItem \"$data\\logs\" -File | sort LastWriteTime | select -Last 1).FullName -Tail 25"), flush=True)


COMPANION = "(Screens).Count -eq 1 -and (Watchers).Count -eq 1 -and -not (Desktop)"
INSTEAD = "(Shell) -match 'CompanionDesktop.exe'"
NORMAL = "(Desktop) -and (Screens).Count -eq 0"


def choose():
    """Turns it on again, as a helper would, and restarts."""
    ask("Copy-Item C:\\try\\old.exe C:\\try\\again.exe -Force; New-Item -ItemType Directory -Force $folder | Out-Null; if (-not (Test-Path $exe)) { AsUser C:\\try\\old.exe --start-instead } else { AsUser $exe --start-instead }")
    check("it is chosen", INSTEAD)
    c.restart()
    check("Companion opens and the desktop does not", COMPANION, 180)
    time.sleep(8)


c.wait_until_on(3600)
print(ask("(Get-CimInstance Win32_OperatingSystem).Caption + ' ' + [Environment]::OSVersion.Version"), flush=True)
site = functools.partial(http.server.SimpleHTTPRequestHandler, directory=str(FILES / "site"))
threading.Thread(target=http.server.ThreadingHTTPServer(("0.0.0.0", 8765), site).serve_forever, daemon=True).start()
print(ask(r"""
New-LocalUser grandpa -Password (ConvertTo-SecureString 'Garden-1940' -AsPlainText -Force) -PasswordNeverExpires | Out-Null
Add-LocalGroupMember -SID S-1-5-32-545 -Member grandpa
$w = 'HKLM:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon'
Set-ItemProperty $w AutoAdminLogon 1; Set-ItemProperty $w DefaultUserName grandpa; Set-ItemProperty $w DefaultPassword 'Garden-1940'
Remove-ItemProperty $w AutoLogonCount -ErrorAction SilentlyContinue
reg add 'HKLM\Software\Policies\Microsoft\Windows\OOBE' /v DisablePrivacyExperience /t REG_DWORD /d 1 /f
powercfg /change monitor-timeout-ac 0; powercfg /change standby-timeout-ac 0
netsh interface portproxy add v4tov4 listenaddress=127.0.0.1 listenport=8765 connectaddress=172.17.0.1 connectport=8765
foreach ($f in 'old', 'new') { Invoke-WebRequest "http://172.17.0.1:8099/$f.exe" -OutFile "C:\try\$f.exe" -UseBasicParsing }"""), flush=True)
c.restart()
check("somebody signs in to the normal desktop", "Desktop", 300)
time.sleep(60)
ask("""New-Item -ItemType Directory -Force $data | Out-Null
[IO.File]::WriteAllText("$data\\settings.json", '{"setup_done":true,"seen_paper":true,"name":"Grandpa"}')
icacls $data /grant 'grandpa:(OI)(CI)F' | Out-Null; icacls $data /setowner grandpa /t | Out-Null
AsUser C:\\try\\old.exe""")
check("an opened download installs itself, and changes nothing else", "(Test-Path $exe) -and -not (Shell) -and (Screens).Count -eq 1")
time.sleep(5)
ask("Mine | ? { $_.Name -like 'old*' } | % { Stop-Process -Id $_.ProcessId -Force }")
choose()

# Faults while it is open.
ask("Stop-Process -Id (Screens)[0].ProcessId -Force")
time.sleep(3)
check("a screen that stops is opened again", COMPANION)
time.sleep(12)
ask("Stop-Process -Id (Watchers)[0].ProcessId -Force")
time.sleep(12)
check("a watcher that stops is opened again, with one screen", COMPANION)
time.sleep(12)
ask("Stop-Process -Id (Watchers)[0].ProcessId -Force; (Screens) | % { Stop-Process -Id $_.ProcessId -Force }")
check("the second time, the normal desktop comes", NORMAL)
check("and it stays", "-not (Shell)")
choose()

# The keys.
if yes("Get-CimInstance Win32_SoundDevice"):
    c.key("volumeup")
    time.sleep(2)
    c.picture("volume key")
c.key("meta_l", "equal")
check("the Magnifier key works", "Get-Process Magnify -ErrorAction SilentlyContinue", 20)
ask("Get-Process Magnify | Stop-Process -Force")
c.key("ctrl", "meta_l", "ret")
check("the Narrator key works", "Get-Process Narrator -ErrorAction SilentlyContinue", 20)
ask("Get-Process Narrator | Stop-Process -Force")
c.key("ctrl", "alt", "home")
time.sleep(4)
c.picture("the helper is asked")
c.key("y")
check("a helper gets the normal desktop with the keyboard", NORMAL)
check("but it is still chosen for next time", INSTEAD)
time.sleep(10)
c.key("meta_l")
time.sleep(5)
c.picture("the Start menu afterwards")

# A screen that has frozen.
c.restart()
check("Companion opens again at the next sign-in", COMPANION, 180)
time.sleep(15)
ask(r"""Add-Type -Name T -Namespace W -MemberDefinition '[DllImport("kernel32")] public static extern IntPtr OpenThread(int a, bool b, int c); [DllImport("kernel32")] public static extern int SuspendThread(IntPtr h);'
$script = (Get-Process -Id (Screens)[0].ProcessId); $first = $script.Threads | sort StartTime | select -First 1
[W.T]::SuspendThread([W.T]::OpenThread(2, $false, $first.Id)); Set-Content C:\try\frozen $script.Id""")
check("a frozen screen is opened again", COMPANION + " -and (Screens)[0].ProcessId -ne (Get-Content C:\\try\\frozen)", 200)

# Shift while signing in.
ask("shutdown /r /f /t 1")
time.sleep(5)
end = time.time() + 150
while time.time() < end:
    try:
        c.hold("shift", True)
    except Exception:
        pass
    time.sleep(1)
c.hold("shift", False)
c.wait_until_on(300)
check("holding Shift while signing in brings the normal desktop", NORMAL, 60)
check("but it is still chosen for next time", INSTEAD)
c.restart()
check("Companion opens again at the next sign-in", COMPANION, 180)

# A new version.
check("a new version comes", "(Get-Content \"$data\\update\\state.json\" -Raw) -match '0.99.0'", 240)
time.sleep(5)
c.restart()
check("the new version is put in place", "(Get-FileHash $exe).Hash -eq (Get-FileHash C:\\try\\new.exe).Hash", 180)
check("Companion is open", COMPANION)
c.restart()
check("the new version opens by itself", COMPANION, 180)
check("and it is still chosen", INSTEAD)

# Files that are missing or spoiled.
ask("Remove-Item $exe -Force; Mine | ? { $_.Name -like 'Companion*' } | % { Stop-Process -Id $_.ProcessId -Force }; Remove-Item $exe -Force -ErrorAction SilentlyContinue; Test-Path $exe")
c.restart()
check("without the program, the version before opens", "(Screens).Count -ge 1", 180)
ask("Mine | ? { $_.Name -like 'cmd*' -or $_.Name -like 'Companion*' } | % { Stop-Process -Id $_.ProcessId -Force }; sleep 2; Remove-Item $folder -Recurse -Force")
c.restart()
check("with nothing left, the normal desktop comes", "Desktop", 120)
check("and it stays", "-not (Shell)")
choose()
ask("Mine | ? { $_.Name -like 'cmd*' -or $_.Name -like 'Companion*' } | % { Stop-Process -Id $_.ProcessId -Force }; sleep 2; Set-Content $exe ('not a program ' * 9999); Remove-Item \"$folder\\*.previous.exe\" -Force -ErrorAction SilentlyContinue")
c.restart()
time.sleep(40)
c.picture("a spoiled program")
c.key("ret")
time.sleep(5)
c.key("ret")
check("with a spoiled program, the normal desktop comes", "Desktop", 120)
ask("Remove-Item $exe -Force")
choose()

# A program that can never stay open.
for _ in range(4):
    ask("(Screens) | % { Stop-Process -Id $_.ProcessId -Force }")
    time.sleep(6)
check("after four faults, the normal desktop comes", "Desktop", 120)
check("and it stays", "-not (Shell)")
choose()

# Taking it away.
ask("AsUser $exe --uninstall")
check("removing Companion brings the normal desktop back for good", "(Desktop) -and -not (Shell)", 60)
ask("Remove-Item $exe -Force -ErrorAction SilentlyContinue")
choose()

# Safe mode. Nothing can be asked there, so only the picture shows it.
ask("bcdedit /set '{current}' safeboot minimal; shutdown /r /f /t 5")
time.sleep(150)
c.picture("safe mode")
print("\n".join(["", *(f"FAILED: {what}" for what in failed)]) if failed else "Everything went as it should.")
sys.exit(bool(failed))
