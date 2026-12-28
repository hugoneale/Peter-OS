"""Starts a whole pretend computer with Companion instead of the Windows desktop,
then breaks it in every way that could leave somebody at an empty screen.

    python3 try-instead.py home|pro|ten WORK FILES [shift|update]

The last word tries only that part.

FILES holds old.exe and new.exe, built as in try-updates.py, and a folder `site`
with version 1000.99.0 published and signed in it.
"""
import functools, http.server, pathlib, sys, threading, time
from computer import Computer

EDITION, WORK, FILES = sys.argv[1], sys.argv[2], pathlib.Path(sys.argv[3]).resolve()
ONLY = (sys.argv[4:] or [""])[0]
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
# The comma keeps a list of one a list.
function Screens { ,@(Mine | ? { $_.CommandLine -match '--screen' }) }
function Watchers { ,@(Mine | ? { $_.CommandLine -match '--guarded' }) }
function Guards { ,@(Mine | ? { $_.CommandLine -match '--instead-of-windows' }) }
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


def stop(which):
    """Stops these with a fault, and makes sure that it really happened. The guard
    goes first, as it would open the others again."""
    end = time.time() + 20
    while not yes(f"@(@({which}) | % {{ $_ }}).Count") and time.time() < end:
        time.sleep(1)  # one may be on its way
    gone = ask(f"$those = @({which}) | % {{ $_ }} | sort {{ $_.CommandLine -notmatch '--instead' }}; $those | % {{ Stop-Process -Id $_.ProcessId -Force }}; for ($i = 0; $i -lt 20 -and ($those | ? {{ Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue }}); $i++) {{ sleep -Milliseconds 500 }}; \"$(@($those).Count) $(@($those | ? {{ Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue }}).Count)\"")
    if gone.startswith("0 ") or not gone.endswith(" 0"):
        failed.append(f"stopping {which}: {gone}")
        print("FAILED  to stop", which, gone, flush=True)


ALL = "Mine | ? { $_.Name -like 'CompanionDesktop*' }"
COMPANION = "(Screens).Count -eq 1 -and (Watchers).Count -eq 1 -and (Guards).Count -eq 1 -and -not (Desktop)"
BEFORE = "(Get-FileHash $exe).Hash -eq (Get-FileHash C:\\try\\old.exe).Hash"
INSTEAD = "(Shell) -match 'CompanionDesktop.exe'"
NORMAL = "(Desktop) -and (Screens).Count -eq 0"


def choose():
    """Turns it on again, as a helper would, and restarts."""
    ask("Copy-Item C:\\try\\old.exe C:\\try\\again.exe -Force; New-Item -ItemType Directory -Force $folder | Out-Null; if (-not (Test-Path $exe)) { AsUser C:\\try\\old.exe --start-instead } else { AsUser $exe --start-instead }")
    check("it is chosen", INSTEAD)
    c.restart()
    check("Companion opens and the desktop does not", COMPANION, 180)
    time.sleep(8)


def shift():
    """Shift while signing in, as docs/instead-of-windows.md tells a helper to."""
    ask("Set-ItemProperty 'HKLM:\\Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon' AutoAdminLogon 0")
    c.restart()
    time.sleep(25)
    c.key("ret")
    time.sleep(6)
    c.type("Garden-1940")
    c.picture("signing in")
    c.key("ret")
    for turn in range(1, 4):
        time.sleep(0.5)
        c.hold("shift", True)
        time.sleep(10)
        c.hold("shift", False)
        if yes(NORMAL):
            break
    print(f"Shift was held {turn} times", flush=True)
    check("holding Shift while signing in brings the normal desktop", NORMAL, 60)
    check("but it is still chosen for next time", INSTEAD)
    ask("Set-ItemProperty 'HKLM:\\Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon' AutoAdminLogon 1")
    c.restart()
    check("Companion opens again at the next sign-in", COMPANION, 180)


def update():
    # A new version. There is none before this, so that it can't be mistaken for a
    # screen that was opened again.
    threading.Thread(target=http.server.ThreadingHTTPServer(("0.0.0.0", 8765), site).serve_forever, daemon=True).start()
    c.restart()
    check("a new version comes", "(Get-Content \"$data\\update\\state.json\" -Raw) -match '1000.99.0'", 240)
    time.sleep(5)
    c.restart()
    check("the new version is put in place", "(Get-FileHash $exe).Hash -eq (Get-FileHash C:\\try\\new.exe).Hash", 180)
    check("Companion is open", COMPANION)
    c.restart()
    check("the new version opens by itself", COMPANION, 180)
    check("and it is still chosen", INSTEAD)
    # It turns out to be bad after all.
    for _ in range(4):
        if yes(BEFORE):
            break
        stop("Screens")
        time.sleep(6)
    check("a new version that keeps stopping makes way for the one before", BEFORE + " -and " + COMPANION, 60)
    check("which is still chosen", INSTEAD)
    # Everything after this is as if there had never been a new version.
    stop(ALL)
    ask("sleep 2; Remove-Item $folder, \"$data\\update\" -Recurse -Force; Test-Path $exe")


def never_opens():
    # A program that can never stay open.
    for _ in range(4):
        if yes("Desktop"):
            break  # this computer's own fault with OpenGL also counted
        stop("Screens")
        time.sleep(6)
    check("after four faults, the normal desktop comes", "Desktop", 120)
    check("a new version comes and is tried", "(Get-FileHash $exe).Hash -eq (Get-FileHash C:\\try\\new.exe).Hash", 200)
    check("but it leaves the normal desktop as it is", "(Desktop) -and -not (Shell)")
    choose()


def finish():
    print("\n".join(["", *(f"FAILED: {what}" for what in failed)]) if failed else "Everything went as it should.")
    sys.exit(bool(failed))


c.wait_until_on(3600)
print(ask("(Get-CimInstance Win32_OperatingSystem).Caption + ' ' + [Environment]::OSVersion.Version"), flush=True)
site = functools.partial(http.server.SimpleHTTPRequestHandler, directory=str(FILES / "site"))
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

if ONLY == "shift":
    for _ in range(3):
        shift()
    finish()
if ONLY == "update":
    update()
    choose()
    never_opens()
    finish()

# Faults while it is open.
stop("Screens")
time.sleep(3)
check("a screen that stops is opened again", COMPANION)
for turn in ("once", "twice"):
    time.sleep(12)
    stop("Watchers")
    time.sleep(12)
    check(f"a watcher that stops {turn} is opened again, with one screen", COMPANION)
time.sleep(12)
stop("Watchers")
check("the third time, the normal desktop comes", NORMAL)
check("and it stays for good", "-not (Shell)")
choose()
stop(ALL)
time.sleep(5)
c.picture("everything stopped at the same moment")
c.restart()
check("switching off and on brings Companion back", COMPANION, 180)

# Setup, put on again over a Companion that is open.
time.sleep(10)
ask("Copy-Item C:\\try\\old.exe C:\\try\\Companion-Setup.exe -Force; AsUser C:\\try\\Companion-Setup.exe '--setup --quiet'")
check("Setup brings the normal desktop, and not an empty screen", NORMAL, 60)
check("and it is still chosen after Setup", INSTEAD + " -and (Test-Path $exe)")

# What else starts with the computer.
ask(r"""$run = "Registry::HKEY_USERS\$sid\Software\Microsoft\Windows\CurrentVersion"
Set-ItemProperty "$run\Run" Wanted 'cmd.exe /c echo x > %USERPROFILE%\wanted.txt' -Type ExpandString
Set-ItemProperty "$run\Run" Unwanted 'cmd.exe /c echo x > C:\Users\grandpa\unwanted.txt'
New-Item -Force "$run\Explorer\StartupApproved\Run" -ErrorAction SilentlyContinue | Out-Null
Set-ItemProperty "$run\Explorer\StartupApproved\Run" Unwanted ([byte[]](3,0,0,0,0,0,0,0,0,0,0,0)) -Type Binary""")
c.restart()
check("other programs start too", r"Test-Path C:\Users\grandpa\wanted.txt", 180)
check("but not one that was turned off", r"-not (Test-Path C:\Users\grandpa\unwanted.txt)")
check("Companion is in front of them", COMPANION)

# The keys.
time.sleep(10)
ask("Get-CimInstance Win32_SoundDevice | select -Expand Name; $data")
for key in ("volumedown", "volumeup", "audiomute"):
    c.key(key)
    time.sleep(3)
    c.picture(f"after {key}")
check("Companion heard the volume keys", "(Get-Content (Get-ChildItem \"$data\\logs\" -File).FullName -Raw) -match 'volume key'", 10)
c.key("meta_l", "equal")
check("the Magnifier key works", "Get-Process Magnify -ErrorAction SilentlyContinue", 20)
ask("Get-Process Magnify | Stop-Process -Force")
c.key("ctrl", "meta_l", "ret")
check("the Narrator key works", "Get-Process Narrator -ErrorAction SilentlyContinue", 20)
ask("Get-Process Narrator | Stop-Process -Force")
time.sleep(3)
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


def freeze():
    time.sleep(15)
    ask(r"""Add-Type -Name T -Namespace W -MemberDefinition '[DllImport("kernel32")] public static extern IntPtr OpenThread(int a, bool b, int c); [DllImport("kernel32")] public static extern int SuspendThread(IntPtr h);'
$script = (Get-Process -Id (Screens)[0].ProcessId); $first = $script.Threads | sort StartTime | select -First 1
[W.T]::SuspendThread([W.T]::OpenThread(2, $false, $first.Id)); Set-Content C:\try\frozen $script.Id""")


freeze()
check("a frozen screen is opened again", COMPANION + " -and (Screens)[0].ProcessId -ne (Get-Content C:\\try\\frozen)", 200)
freeze()
time.sleep(12)
c.key("ctrl", "alt", "home")
time.sleep(4)
c.picture("the helper is asked over a frozen screen")
c.key("y")
check("a helper gets the normal desktop from a frozen screen", NORMAL, 40)

shift()

update()

# Files that are missing or spoiled.
for turn in ("first", "second"):
    c.restart()
    check(f"with the program gone, the normal desktop comes the {turn} time", "Desktop", 120)
choose()
stop(ALL)
ask("sleep 2; " + "[IO.File]::WriteAllText($exe, 'not a program ' * 9999)")
c.restart()
check("with a spoiled program, the normal desktop comes", "Desktop", 120)
ask("Remove-Item $exe -Force")
choose()
stop(ALL)
ask("sleep 2; " + "[IO.File]::WriteAllBytes($exe, [IO.File]::ReadAllBytes($exe)[0..200000])")
c.restart()
check("with half a program, the normal desktop comes", "Desktop", 120)
ask("Remove-Item $exe -Force")
choose()

never_opens()

# Taking it away.
ask("AsUser $exe '--uninstall --quiet'")
check("removing Companion brings the normal desktop back for good", "(Desktop) -and -not (Shell) -and (Screens).Count -eq 0", 60)
check("and its program is gone", "-not (Test-Path $exe)", 60)
choose()

# Safe mode. Nothing can be asked there, so only the picture shows it.
ask("bcdedit /set '{current}' safeboot minimal; shutdown /r /f /t 5")
for minute in range(2, 6):
    time.sleep(75)
    c.picture(f"safe mode {minute}")
finish()
