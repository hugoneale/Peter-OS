#!/usr/bin/env python3
"""Has a published Companion take the real, signed files of an update before anybody
else can, on a Windows computer that is thrown away afterwards.

    python scripts/try-real-update.py <way> <folder>

The folder holds `from/` and `to/`, each with CompanionDesktop.exe, and `to/` also with
companion-update.json; `early.exe`, if there was a copy before the first release; and
`records/`, as the `from` version saved them. The ways, each for a fresh computer:

    works   The update is taken. Later it keeps closing, so the version before returns.
    stops   Damaged and forged updates are left alone, and one that stops is undone.
    power   The electricity fails while the update is being tried.

    held    Something is reading the installed program, so it can't be changed over yet.
    torn    Something holds both files at the worst moment, so that neither the change
            nor going back can be made, and no program is left where it is installed.

The programs are not changed at all, so they look on github.com. This computer is told
that github.com is itself, and to believe a certificate made here. Never run it on a
computer that somebody uses: it changes whom the computer trusts, and installs Companion.
What was saved is copied to `<folder>/kept` at each stage, for the test in
crates/core/tests/saved.rs to compare.
"""
import ctypes
import hashlib
import http.server
import json
import os
import pathlib
import shutil
import ssl
import subprocess
import sys
import threading
import time

WAY, HERE = sys.argv[1], pathlib.Path(sys.argv[2]).resolve()
if os.environ.get("GITHUB_ACTIONS") != "true" or os.name != "nt":
    sys.exit("This is only for a Windows computer of GitHub's that is thrown away afterwards.")
LOCAL = pathlib.Path(os.environ["LOCALAPPDATA"])
DATA = LOCAL / "CompanionDesktop"
INSTALLED = LOCAL / "Programs/Companion Desktop/CompanionDesktop.exe"
BEFORE = INSTALLED.with_name("CompanionDesktop.previous.exe")
DOWNLOADS = pathlib.Path(os.environ["USERPROFILE"]) / "Downloads"
HOSTS = pathlib.Path(os.environ["SystemRoot"]) / "System32/drivers/etc/hosts"
OLD, NEW = HERE / "from/CompanionDesktop.exe", HERE / "to/CompanionDesktop.exe"
NOTICE = (HERE / "to/companion-update.json").read_bytes()
VERSION = json.loads(json.loads(NOTICE)["notice"])["version"]
RELEASES = "/hugoneale/Peter-OS/releases"
# Companion writes in this one by itself: which reminders it has given.
CHANGES = {"calendar.json", "calendar.backup.json"}

asked = []
served = {"notice": NOTICE, "program": NEW.read_bytes()}


class GitHub(http.server.BaseHTTPRequestHandler):
    """Answers as github.com does, with the update as if it had been published."""

    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def do_GET(self):
        asked.append(self.path)
        latest, exact = f"{RELEASES}/latest/download/", f"{RELEASES}/download/v{VERSION}/"
        if self.path.startswith(latest):
            self.send_response(302)
            self.send_header("Location", exact + self.path[len(latest):])
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        body = {exact + "companion-update.json": served["notice"], exact + "CompanionDesktop.exe": served["program"]}.get(self.path)
        if body is None:
            self.send_error(404)
            return
        start = self.headers.get("Range", "")
        start = int(start.removeprefix("bytes=").split("-")[0]) if start else None
        self.send_response(200 if start is None else 206)
        if start is not None:
            self.send_header("Content-Range", f"bytes {start}-{len(body) - 1}/{len(body)}")
        self.send_header("Content-Length", str(len(body) - (start or 0)))
        self.end_headers()
        self.wfile.write(body[start or 0:])


def pretend():
    """From here on, github.com is this computer."""
    run = lambda *command: subprocess.run(command, check=True, capture_output=True)
    key, certificate = HERE / "test.key", HERE / "test.pem"
    run("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=github.com", "-addext", "subjectAltName=DNS:github.com",
        "-addext", "extendedKeyUsage=serverAuth", "-keyout", str(key), "-out", str(certificate))
    run("certutil", "-addstore", "-f", "Root", str(certificate))
    with HOSTS.open("a") as hosts:
        hosts.write("\n127.0.0.1 github.com\n")
    run("ipconfig", "/flushdns")
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 443), GitHub)
    secure = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    secure.load_cert_chain(certificate, key)
    server.socket = secure.wrap_socket(server.socket, server_side=True)
    threading.Thread(target=server.serve_forever, daemon=True).start()


def state():
    try:
        return json.loads((DATA / "update/state.json").read_text())
    except (OSError, ValueError):
        return {}


def now():
    return (state().get("now") or {}).get("version")


def ready():
    return (state().get("ready") or {}).get("version")


def refused():
    return any(one["version"] == VERSION for one in state().get("refused", []))


def same(a, b):
    return a.exists() and hashlib.sha256(a.read_bytes()).digest() == hashlib.sha256(b.read_bytes()).digest()


def processes(kind=""):
    """The numbers of the copies of Companion that were started with `kind`."""
    query = "Get-CimInstance Win32_Process | Where-Object { $_.Name -like 'Companion*' } | ForEach-Object { \"$($_.ProcessId) $($_.CommandLine)\" }"
    out = subprocess.run(["powershell", "-NoProfile", "-Command", query], capture_output=True, text=True).stdout
    return [int(line.split()[0]) for line in out.splitlines() if line.strip() and kind in line]


def stop(kind=""):
    """Like pulling out the plug, or like a fault in the screen."""
    for number in processes(kind):
        subprocess.run(["taskkill", "/F", "/PID", str(number)], capture_output=True)


def start(program=INSTALLED):
    subprocess.Popen([str(program)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def restart():
    stop()
    time.sleep(1)
    start()


def logs():
    return "\n".join(log.read_text(errors="replace") for log in sorted((DATA / "logs").glob("*")))


def fail(what):
    print(logs(), json.dumps(state(), indent=1), "\n".join(asked), sep="\n")
    picture("failed")
    sys.exit(f"FAILED: {what}")


def wait(what, done, seconds=300):
    started = time.time()
    while not done():
        if time.time() - started > seconds:
            fail(f"{what}, after {seconds} seconds")
        time.sleep(0.3)
    print(f"ok  {what} ({time.time() - started:.0f} s)", flush=True)


def check(what, right):
    if not right:
        fail(what)
    print(f"ok  {what}", flush=True)


def records():
    return {file.name: file.read_bytes() for file in DATA.iterdir() if file.is_file()}


def keep(stage):
    """What is saved now, to be compared afterwards."""
    folder = HERE / "kept" / WAY / stage
    folder.mkdir(parents=True)
    for name, data in records().items():
        (folder / name).write_bytes(data)
    check(f"nothing was set aside as unreadable ({stage})", not list(DATA.glob("*.damaged.json")))


class Hold:
    """Reads a file as a virus checker might, so that nobody else can move it."""

    READ, OVERLAPPED = 0x8000_0000, 0x4000_0000
    LOCK = 0x0009_0240  # FSCTL_REQUEST_OPLOCK
    # Version 1, 12 bytes: to be told before anybody opens it in a way we don't share.
    WANTED = (1).to_bytes(2, "little") + (12).to_bytes(2, "little") + (3).to_bytes(4, "little") + (1).to_bytes(4, "little")

    class Waiting(ctypes.Structure):
        _fields_ = [("internal", ctypes.c_size_t), ("high", ctypes.c_size_t), ("offset", ctypes.c_uint64), ("event", ctypes.c_void_p)]

    def __init__(self, path, share=1):
        self.windows = ctypes.WinDLL("kernel32", use_last_error=True)
        for name in ("CreateFileW", "CreateEventW"):
            getattr(self.windows, name).restype = ctypes.c_void_p
        self.handle = self.windows.CreateFileW(str(path), ctypes.c_uint32(self.READ), share, None, 3, ctypes.c_uint32(self.OVERLAPPED), None)
        if self.handle in (None, ctypes.c_void_p(-1).value):
            raise ctypes.WinError(ctypes.get_last_error())

    def be_asked(self):
        """Windows makes whoever comes to move this file wait until we close it."""
        self.asking = self.Waiting(event=self.windows.CreateEventW(None, True, False, None))
        self.answer = ctypes.create_string_buffer(32)
        self.windows.DeviceIoControl(ctypes.c_void_p(self.handle), self.LOCK, self.WANTED, len(self.WANTED), self.answer, len(self.answer), ctypes.byref(ctypes.c_uint32()), ctypes.byref(self.asking))
        if ctypes.get_last_error() != 997:
            raise ctypes.WinError(ctypes.get_last_error())

    def wait_to_be_asked(self, seconds):
        if self.windows.WaitForSingleObject(ctypes.c_void_p(self.asking.event), int(seconds * 1000)) != 0:
            fail("nobody came for the file")

    def close(self):
        self.windows.CloseHandle(ctypes.c_void_p(self.handle))


def patiently(do, seconds=10):
    """Something else may be reading the file for a moment."""
    started = time.time()
    while True:
        try:
            return do()
        except OSError as error:
            if time.time() - started > seconds:
                fail(f"could not hold a file: {error}")
            time.sleep(0.02)


def tear():
    """Stops the change-over between its two halves, and holds both files."""

    def gate(path):
        held = Hold(path)
        try:
            held.be_asked()
        except OSError:
            held.close()
            raise
        return held

    # It first clears away an older copy, which is when everything else is ready.
    BEFORE.write_bytes(b"an older copy")
    first = patiently(lambda: gate(BEFORE))
    first.wait_to_be_asked(120)
    coming = INSTALLED.with_name("CompanionDesktop.coming.exe")
    new = patiently(lambda: Hold(coming))
    second = patiently(lambda: gate(coming))
    first.close()
    second.wait_to_be_asked(30)
    # Now the installed program has been moved aside, and the new one is wanted.
    old = patiently(lambda: Hold(BEFORE))
    second.close()
    return new, old


def picture(name):
    folder = HERE / "pictures"
    folder.mkdir(exist_ok=True)
    script = ("Add-Type -AssemblyName System.Windows.Forms, System.Drawing; $s = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds;"
              "$b = New-Object System.Drawing.Bitmap $s.Width, $s.Height; [System.Drawing.Graphics]::FromImage($b).CopyFromScreen($s.Location, [System.Drawing.Point]::Empty, $s.Size);"
              f"$b.Save('{folder / f'{WAY} {name}.png'}')")
    subprocess.run(["powershell", "-NoProfile", "-Command", script], capture_output=True)


def trial():
    """Waits until the new version is open and being tried."""
    wait("the new version is being tried", lambda: processes("--trial") and state().get("trying"))
    time.sleep(4)


def damage():
    """As if the new version had spoilt something before it failed."""
    for name in ("people.json", "favourites.json", "money-locked.json"):
        (DATA / name).write_text("spoilt")


def unspoilt(before):
    after = records()
    return all(after.get(name) == data for name, data in before.items() if name not in CHANGES)


# As Grandpa's computer was: the early copy, with records, and then the release over it.
stop()
shutil.rmtree(DATA, ignore_errors=True)
shutil.copytree(HERE / "records", DATA)
DOWNLOADS.mkdir(exist_ok=True)
early = HERE / "early.exe"
if early.exists():
    if WAY == "stops":
        INSTALLED.parent.mkdir(parents=True)
        shutil.copy(early, INSTALLED)
        start()
    else:
        start(shutil.copy(early, DOWNLOADS / "Companion early.exe"))
    wait("the early copy opens", lambda: processes("--screen"))
    time.sleep(8)
    stop()
    time.sleep(1)
start(shutil.copy(OLD, DOWNLOADS / "CompanionDesktop.exe"))
wait("the published version, opened from Downloads, installs itself", lambda: same(INSTALLED, OLD))
time.sleep(3)
restart()
wait("it opens", lambda: processes("--screen"))
if WAY == "works":
    # The real github.com, with what is really published there.
    wait("it looks on the real GitHub, and believes what is there", lambda: state().get("checked"))
    time.sleep(3)
    check("it takes nothing, as nothing newer is published", ready() is None and same(INSTALLED, OLD))
time.sleep(5)
picture("before")
stop()
keep("before")
before = records()
pretend()

if WAY == "stops":
    genuine = served["program"]
    served["program"] = genuine[:-1] + bytes([genuine[-1] ^ 1])
    start()
    wait("a damaged copy arrives", lambda: any(path.endswith("CompanionDesktop.exe") for path in asked))
    wait("it is thrown away", lambda: "FAILED looking for a new version" in logs())
    check("it is not used", ready() is None and same(INSTALLED, OLD))
    stop()
    served["program"] = genuine
    forged = json.loads(NOTICE)
    forged["notice"] = forged["notice"].replace(VERSION, "999.0.0")
    served["notice"] = json.dumps(forged).encode()
    asked.clear()
    times = logs().count("FAILED looking for a new version")
    start()
    wait("a forged update is left alone", lambda: asked and logs().count("FAILED looking for a new version") > times)
    check("it is not even fetched", ready() is None and not any(path.endswith(".exe") for path in asked))
    stop()
    served["notice"] = NOTICE

time.sleep(1)
start()
wait(f"the real {VERSION} is fetched and believed", lambda: ready() == VERSION, 400)
before = records()
held = []
if WAY == "held":
    held = [Hold(INSTALLED)]
restart()
if WAY == "torn":
    held = tear()
else:
    trial()
if WAY == "stops":
    damage()
    started = time.time()
    while not refused():
        stop("--trial")
        if time.time() - started > 120:
            fail("a version that stops is refused")
    print("ok  a version that stops is refused")
    wait("the version before opens again", lambda: [one for one in processes("--screen") if one not in processes("--trial")])
    check("every record is as it was", unspoilt(before))
    check("the version before is still installed", same(INSTALLED, OLD) and not BEFORE.exists())
    time.sleep(5)
    picture("after going back")
    stop()
    keep("back")
    sys.exit(print("Everything went as it should."))
if WAY == "power":
    damage()
    stop()
    check("it was not kept yet", now() != VERSION and same(INSTALLED, OLD))
    start()
    wait("the records go back once there is power again", lambda: unspoilt(before), 30)

if held:
    wait("the new version works, but can't be put in place", lambda: "could not be put in place" in logs())
    time.sleep(3)
    check("it is used all the same", processes("--trial") and ready() == VERSION)
    check("every record is as it was", unspoilt(before))
    picture("not in place")
if WAY == "held":
    check("the version before is still installed", same(INSTALLED, OLD) and not BEFORE.exists())
if WAY == "torn":
    check("no program is left where it is installed", not INSTALLED.exists() and same(BEFORE, OLD))
for file in held:
    file.close()
if WAY == "torn":
    if b"Companion was missing from where it is installed" not in NEW.read_bytes():
        print(f"::warning::{VERSION} can't mend a change-over that was cut short, as it is from before that was added")
        stop()
        keep("after")
        sys.exit(print("Everything went as it should."))
    wait("the new version puts the one before back", lambda: same(INSTALLED, OLD), 90)
    check("it is still kept as well", same(BEFORE, OLD))
if held:
    restart()

wait("the new version works, and is kept", lambda: now() == VERSION)
check("it is installed, with the one before beside it", same(INSTALLED, NEW) and same(BEFORE, OLD))
picture("after")
restart()
wait("it opens after a restart", lambda: processes("--screen"))
time.sleep(10)
picture("after a restart")
check("it is the new version", f"started, version {VERSION}" in logs() and same(INSTALLED, NEW))
stop()
keep("after")
if WAY == "works":
    start()
    # A computer that can't draw the first way has had a fault of its own by then.
    for _ in range(4):
        wait("the screen is open", lambda: processes("--screen"))
        if refused():
            break
        time.sleep(3)
        stop("--screen")
        time.sleep(4)
    wait("the version before is put back after four faults", lambda: refused() and same(INSTALLED, OLD))
    wait("it opens", lambda: processes("--screen"))
    time.sleep(8)
    picture("after going back")
    stop()
    keep("back")
print("Everything went as it should.")
