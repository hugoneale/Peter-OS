#!/usr/bin/env python3
"""Goes through Companion Setup on Windows as a person would, by the names of its buttons.

    python scripts/try-setup.py old.exe new.exe [folder for pictures]

The programs are the same two as for try-updates.py. Only for a computer that is
thrown away afterwards: it installs Companion, takes it off again, and stops every
copy that is running.
"""
import base64
import json
import os
import pathlib
import shutil
import subprocess
import sys
import time
import winreg

sys.stdout.reconfigure(encoding="utf-8")

OLD, NEW = (pathlib.Path(arg).resolve() for arg in sys.argv[1:3])
PICTURES = pathlib.Path(sys.argv[3]).resolve() if len(sys.argv) > 3 else None
LOCAL = pathlib.Path(os.environ["LOCALAPPDATA"])
DATA = LOCAL / "CompanionDesktop"
FOLDER = LOCAL / "Programs/Companion Desktop"
INSTALLED = FOLDER / "CompanionDesktop.exe"
RUN = r"Software\Microsoft\Windows\CurrentVersion\Run"
UNINSTALL = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\CompanionDesktop"
WINLOGON = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon"
SETUP, COMPANION = "Companion Setup", "Companion Desktop"

# Stays open, as starting PowerShell takes longer than everything it is asked for.
HELPER = r"""
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
$A = [System.Windows.Automation.AutomationElement]
function Find($title, $name) {
  $by = New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, $title)
  foreach ($window in $A::RootElement.FindAll('Children', $by)) {
    foreach ($one in $window.FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition)) {
      if ($one.Current.Name.StartsWith($name)) { return $one }
    }
  }
}
while ($line = [Console]::In.ReadLine()) {
  $what, $title, $name = $line -split "`t"
  try {
    if ($what -eq 'picture') {
      $all = [System.Windows.Forms.SystemInformation]::VirtualScreen
      $picture = New-Object System.Drawing.Bitmap $all.Width, $all.Height
      [System.Drawing.Graphics]::FromImage($picture).CopyFromScreen($all.Location, [System.Drawing.Point]::Empty, $all.Size)
      $picture.Save($title); $answer = 'yes'
    } elseif ($what -eq 'names') {
      $by = New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, $title)
      $answer = ($A::RootElement.FindAll('Children', $by) | ForEach-Object { $_.FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition) } | ForEach-Object { $_.Current.Name }) -join ' | '
    } else {
      $one = Find $title $name
      if (-not $one) { $answer = 'no' }
      elseif ($what -eq 'see') { $answer = 'yes' }
      else {
        $how = $null
        if ($one.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$how)) { $how.Invoke() }
        elseif ($one.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$how)) { $how.Select() }
        elseif ($one.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$how)) { $how.Toggle() }
        else { throw 'it cannot be pressed' }
        $answer = 'yes'
      }
    }
  } catch { $answer = "error $_" }
  [Console]::Out.WriteLine(($answer -replace "[\r\n]+", ' '))
}
"""
helper = subprocess.Popen(["powershell", "-NoProfile", "-EncodedCommand", base64.b64encode(HELPER.encode("utf-16-le")).decode()], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8", errors="replace")


def ask(*words):
    helper.stdin.write("\t".join(words) + "\n")
    helper.stdin.flush()
    return helper.stdout.readline().strip()


def fail(what):
    picture("failed")
    print("Setup:", ask("names", SETUP), "\nCompanion:", ask("names", COMPANION))
    for log in sorted((DATA / "logs").glob("*")):
        print(log.name, log.read_text(errors="replace")[-3000:], sep="\n")
    sys.exit(f"FAILED: {what}")


def wait(what, ready, seconds=60):
    started = time.time()
    while not ready():
        if time.time() - started > seconds:
            fail(f"{what}, after {seconds} seconds")
        time.sleep(0.2)
    print(f"ok  {what} ({time.time() - started:.0f} s)", flush=True)


def check(what, right):
    if not right:
        fail(what)
    print(f"ok  {what}", flush=True)


def picture(name):
    if PICTURES:
        PICTURES.mkdir(exist_ok=True)
        ask("picture", str(PICTURES / f"{name}.png"))


def press(name, title=SETUP, seconds=60):
    last = []

    def pressed():
        last[:] = [ask("press", title, name)]
        return last == ["yes"]

    wait(f"press “{name}”", pressed, seconds)
    time.sleep(0.4)


def sees(name, seconds=60):
    wait(f"it says “{name}”", lambda: ask("see", SETUP, name) == "yes", seconds)


def value(key, name):
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as opened:
            return winreg.QueryValueEx(opened, name)[0]
    except OSError:
        return None


def same(a, b):
    return a.exists() and a.read_bytes() == b.read_bytes()


def shortcuts():
    return [path for path in (pathlib.Path(os.environ["USERPROFILE"]) / "Desktop" / "Companion Desktop.lnk", pathlib.Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs/Companion Desktop.lnk") if path.exists()]


def running(word):
    query = "Get-CimInstance Win32_Process | Where-Object { $_.Name -like 'Companion*' } | ForEach-Object { $_.CommandLine }"
    return word in subprocess.run(["powershell", "-NoProfile", "-Command", query], capture_output=True, text=True).stdout


def stop():
    subprocess.run(["taskkill", "/F", "/IM", "Companion*"], capture_output=True)
    time.sleep(1)


def setup_from(program, folder):
    """The program under the name that people download."""
    path = pathlib.Path(os.environ["RUNNER_TEMP"]) / folder / "Companion-Setup.exe"
    path.parent.mkdir(exist_ok=True)
    shutil.copy(program, path)
    return path


stop()
shutil.rmtree(DATA, ignore_errors=True)
shutil.rmtree(FOLDER, ignore_errors=True)
old, new = setup_from(OLD, "older"), setup_from(NEW, "newer")

print("\nA helper puts the older one on", flush=True)
subprocess.Popen([old])
press("I am helping somebody", seconds=180)
sees("A quick look")
picture("check")
check("nothing is installed yet", not INSTALLED.exists() and not (DATA / "settings.json").exists())
press("Next")
press("Seeing small things")
press("Hearing")
picture("what-is-hard")
press("Next")
press("With the computer")
press("Next")
press("Install")
sees("Companion is ready")
picture("done")
check("it is in the programs folder", same(INSTALLED, OLD))
check("it is on the desktop and in the Start menu", len(shortcuts()) == 2)
check("it starts with the computer", value(RUN, "CompanionDesktop") == f'"{INSTALLED}"')
check("Windows lists it", value(UNINSTALL, "DisplayVersion") and "--uninstall" in value(UNINSTALL, "UninstallString"))
kept = json.loads((DATA / "settings.json").read_text())
check("what was chosen is kept for its first questions", kept["hard"]["seeing"] and kept["hard"]["hearing"] and not kept["hard"]["memory"] and not kept["setup_done"])
press("Open Companion now")
wait("Companion opens from there", lambda: ask("see", COMPANION, "Next") == "yes", 180)
picture("companion")

print("\nA newer one is put over it while it is open", flush=True)
(DATA / "my-words.json").write_text("Grandpa's own words")
subprocess.Popen([new])
press("Change to this newer version", seconds=180)
sees("Companion is open now")
check("it can't go on yet", ask("see", SETUP, "Next") == "no")
press("Close Companion")
# It starts with the computer, so Companion offers to stop that as well.
press("Yes, just for now", COMPANION)
press("Next")
press("Install")
sees("Companion is ready")
check("the newer one is in place", same(INSTALLED, NEW))
check("Windows lists the new version", value(UNINSTALL, "DisplayVersion") == "1000.99.0")
check("it still starts with the computer", value(RUN, "CompanionDesktop") is not None)
check("the choices are as they were", json.loads((DATA / "settings.json").read_text())["hard"] == kept["hard"])
press("Not now")

print("\nAn older one is refused", flush=True)
subprocess.Popen([old])
sees("The Companion on this computer is newer", 180)
check("it does not offer to change it", ask("see", SETUP, "Change to") == "no" and ask("see", SETUP, "Mend it") == "no")
press("Close Setup")
wait("the window closes", lambda: not running("--setup-screen"))
check("without a window it is refused as well", subprocess.run([old, "--quiet"]).returncode != 0 and same(INSTALLED, NEW))

print("\nIt is taken off in Windows Settings", flush=True)
subprocess.Popen(value(UNINSTALL, "UninstallString"))
press("Take it off", seconds=180)
sees("Companion has been taken off")
picture("removed")
# Longer than anybody takes to read it, as the program can't go while it is open.
time.sleep(6)
press("Finish")
wait("its folder is gone", lambda: not FOLDER.exists())
check("nothing of it starts or is listed", value(RUN, "CompanionDesktop") is None and value(UNINSTALL, "DisplayName") is None and not shortcuts())
check("what was written is still there", (DATA / "my-words.json").read_text() == "Grandpa's own words")

print("\nWithout a window", flush=True)
check("it is put on", subprocess.run([new, "--quiet", "--with-computer"]).returncode == 0 and same(INSTALLED, NEW) and value(RUN, "CompanionDesktop"))
subprocess.Popen([INSTALLED, "--window"])
wait("it is open", lambda: running("--screen"), 180)
check("it is taken off, open or not", subprocess.run(value(UNINSTALL, "QuietUninstallString")).returncode == 0)
wait("its folder is gone", lambda: not FOLDER.exists())
check("Windows starts as it did", value(WINLOGON, "Shell") is None)
stop()
helper.stdin.close()
print("\nEverything went as it should.")
