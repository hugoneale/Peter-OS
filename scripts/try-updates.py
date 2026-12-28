#!/usr/bin/env python3
"""Updates a real Companion on Windows, breaks it, and checks that it comes back.

    python scripts/try-updates.py old.exe new.exe companion-sign.exe

Both programs are built with COMPANION_TEST_UPDATE_ADDRESS=http://127.0.0.1:8765 and
COMPANION_TEST_UPDATE_KEY, and the new one also with COMPANION_TEST_VERSION=1000.99.0,
which is higher than any real version, as a lower one would never be taken.
COMPANION_UPDATE_SECRET holds the matching test key. Only for a computer that is
thrown away afterwards: it installs Companion and stops every copy that is running.
On Linux it uses Wine, when WINEPREFIX is set.
"""
import functools
import hashlib
import http.server
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import threading
import time

OLD, NEW, SIGN = (pathlib.Path(arg).resolve() for arg in sys.argv[1:4])
WINE = [] if os.name == "nt" else ["wine"]
if WINE:
    prefix = pathlib.Path(os.environ["WINEPREFIX"])
    LOCAL = next(path for path in (prefix / "drive_c/users").iterdir() if path.name != "Public") / "AppData/Local"
    WHOAMI = prefix / "drive_c/windows/system32/whoami.exe"
else:
    LOCAL = pathlib.Path(os.environ["LOCALAPPDATA"])
    WHOAMI = pathlib.Path(os.environ["SystemRoot"]) / "System32/whoami.exe"
DATA = LOCAL / "CompanionDesktop"
INSTALLED = LOCAL / "Programs/Companion Desktop/CompanionDesktop.exe"
BEFORE = INSTALLED.with_name("CompanionDesktop.previous.exe")
SITE = pathlib.Path(tempfile.mkdtemp())
PEOPLE = json.dumps({"marker": "Grandpa's own words"})


# The program's own icon, without which Windows shows a plain white page. Its smallest
# picture is looked for as it stands in the file.
icon = (pathlib.Path(__file__).resolve().parent.parent / "assets/icon.ico").read_bytes()
length, start = (int.from_bytes(icon[at : at + 4], "little") for at in (14, 18))
for program in (OLD, NEW):
    if icon[start : start + length] not in program.read_bytes():
        sys.exit(f"{program.name} does not have Companion's icon in it")


class Site(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


def publish(version, program):
    folder = SITE / f"download/v{version}"
    folder.mkdir(parents=True)
    shutil.copy(program, folder / "CompanionDesktop.exe")
    news = SITE / "news.txt"
    news.write_text("A test.")
    latest = SITE / "latest/download"
    latest.mkdir(parents=True, exist_ok=True)
    subprocess.run([SIGN, folder / "CompanionDesktop.exe", version, news, latest / "companion-update.json"], check=True)


def state():
    try:
        return json.loads((DATA / "update/state.json").read_text())
    except (OSError, ValueError):
        return {}


def same(a, b):
    return a.exists() and hashlib.sha256(a.read_bytes()).digest() == hashlib.sha256(b.read_bytes()).digest()


def processes(only_screens):
    """The process numbers of Companion, by what they were started with."""
    if WINE:
        found = []
        for entry in pathlib.Path("/proc").iterdir():
            if entry.name.isdigit():
                try:
                    line = (entry / "cmdline").read_bytes().decode(errors="replace")
                except OSError:
                    continue
                if ("CompanionDesktop" in line or "old.exe" in line.split("\0")[0]) and ("--screen" in line or not only_screens):
                    found.append(int(entry.name))
        return found
    query = "Get-CimInstance Win32_Process | Where-Object { $_.Name -like 'CompanionDesktop*' -or $_.Name -eq 'old.exe' } | ForEach-Object { \"$($_.ProcessId) $($_.CommandLine)\" }"
    out = subprocess.run(["powershell", "-NoProfile", "-Command", query], capture_output=True, text=True).stdout
    return [int(line.split()[0]) for line in out.splitlines() if line.strip() and ("--screen" in line or not only_screens)]


def stop(only_screens=False):
    """Like pulling out the plug, or like a fault in the screen."""
    for number in processes(only_screens):
        if WINE:
            subprocess.run(["kill", "-9", str(number)], stderr=subprocess.DEVNULL)
        else:
            subprocess.run(["taskkill", "/F", "/PID", str(number)], capture_output=True)


def start():
    subprocess.Popen([*WINE, str(INSTALLED), "--window"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def wait(what, ready, seconds=300):
    started = time.time()
    while not ready():
        if time.time() - started > seconds:
            for log in sorted((DATA / "logs").glob("*")):
                print(log.name, log.read_text(errors="replace"), sep="\n")
            sys.exit(f"FAILED: {what}, after {seconds} seconds. {json.dumps(state(), indent=1)}")
        time.sleep(0.3)
    print(f"ok  {what} ({time.time() - started:.0f} s)", flush=True)


def check(what, right):
    if not right:
        sys.exit(f"FAILED: {what}. {json.dumps(state(), indent=1)}")
    print(f"ok  {what}", flush=True)


def fetch_and_restart(version):
    stop()
    time.sleep(1)
    start()
    wait(f"{version} is fetched", lambda: (state().get("ready") or {}).get("version") == version)
    stop()
    time.sleep(1)
    start()


def refused(version):
    return any(one["version"] == version for one in state().get("refused", []))


handler = functools.partial(Site, directory=str(SITE))
threading.Thread(target=http.server.ThreadingHTTPServer(("127.0.0.1", 8765), handler).serve_forever, daemon=True).start()
stop()
shutil.rmtree(DATA, ignore_errors=True)
shutil.rmtree(INSTALLED.parent, ignore_errors=True)
DATA.mkdir(parents=True)
(DATA / "settings.json").write_text(json.dumps({"setup_done": True, "seen_paper": True, "name": "Grandpa"}))
(DATA / "my-words.json").write_text(PEOPLE)

# Somebody already has records, and opens a download that is not installed.
subprocess.Popen([*WINE, str(OLD)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
wait("an opened download installs itself", lambda: same(INSTALLED, OLD))
time.sleep(3)

# A program that closes with a fault at once.
publish("1000.97.0", WHOAMI)
fetch_and_restart("1000.97.0")
wait("a version that stops is refused", lambda: refused("1000.97.0"))
wait("the old version opens again", lambda: processes(True))
check("the old version is still installed", same(INSTALLED, OLD) and not BEFORE.exists())

# A file that is not a program at all.
junk = SITE / "junk"
junk.write_bytes(b"not a program" * 1000)
publish("1000.98.0", junk)
fetch_and_restart("1000.98.0")
wait("a version that Windows can't open is refused", lambda: refused("1000.98.0"))
wait("the old version opens again", lambda: processes(True))
check("the old version is still installed", same(INSTALLED, OLD) and not BEFORE.exists())

publish("1000.99.0", NEW)
fetch_and_restart("1000.99.0")
wait("a version that works is accepted", lambda: (state().get("now") or {}).get("version") == "1000.99.0")
check("it is installed, with the old one beside it", same(INSTALLED, NEW) and same(BEFORE, OLD))
check("it is still open", processes(True))
stop()
time.sleep(1)
start()
wait("it opens after the computer restarts", lambda: processes(True))
time.sleep(5)
check("it is not tried again", state().get("ready") is None and same(INSTALLED, NEW))

# A fault that only shows later: the screen keeps closing by itself.
# A computer that can't draw the first way has had a fault of its own by then.
for _ in range(4):
    wait("the screen is open", lambda: processes(True))
    if refused("1000.99.0"):
        break
    time.sleep(3)
    stop(only_screens=True)
    time.sleep(4)
wait("the old version is put back after four faults", lambda: refused("1000.99.0") and (state().get("now") or {}).get("version") != "1000.99.0")
check("the old version is installed", same(INSTALLED, OLD))
wait("the old version is open", lambda: processes(True))
check("nothing of the user's has changed", (DATA / "my-words.json").read_text() == PEOPLE and json.loads((DATA / "settings.json").read_text())["name"] == "Grandpa")
stop()
print("Everything went as it should.")
