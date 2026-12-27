"""A whole pretend Windows computer, so that switching on, signing in and the
keyboard can be tried for real. It needs Linux with KVM and Docker, as GitHub's
Linux machines have. Nothing here ever touches a real person's computer."""
import base64, functools, http.server, io, json, os, pathlib, queue, shutil, socket, subprocess, sys, threading, time

from PIL import Image  # python3-pil

IMAGE = "docker.io/dockurr/windows@sha256:16fd7c39a3e48bb946d29c59dc6015942e5b900a1fa5d7e5552053bfc48ee2ea"
# Microsoft's own keys for choosing an edition during set-up. They activate nothing.
EDITIONS = {"home": "YTMG3-N6DKC-DKB77-7M9GH-8HVX7", "pro": "VK7JG-NPHTM-C97JM-9MPGT-3V66T", "ten": None}
HERE = pathlib.Path(__file__).resolve().parent


class Computer:
    def __init__(self, edition, work, files):
        self.work = pathlib.Path(work).resolve()
        self.storage = self.work / "storage"
        self.pictures = self.work / "pictures"
        self.storage.mkdir(parents=True, exist_ok=True)
        self.pictures.mkdir(exist_ok=True)
        self.heard, self.order = time.time(), None
        self.asks, self.answers = queue.Queue(), queue.Queue()
        self.serve(files)
        answers_at = f"/run/assets/win{10 if edition == 'ten' else 11}x64.xml"
        found = subprocess.run(["docker", "run", "--rm", "--entrypoint", "cat", IMAGE, answers_at], check=True, capture_output=True, text=True).stdout
        if EDITIONS[edition]:
            assert EDITIONS["pro"] in found, "the answers for Windows set-up have changed"
            found = found.replace(EDITIONS["pro"], EDITIONS[edition])
        answers = self.work / "answers.xml"
        answers.write_text(found.replace("<EnableLUA>false", "<EnableLUA>true"))
        subprocess.run(["docker", "rm", "-f", "computer"], capture_output=True)
        subprocess.run(["docker", "run", "-d", "--name", "computer", "-e", f"VERSION={10 if edition == 'ten' else 11}", "-e", "RAM_SIZE=8G", "-e", "CPU_CORES=4", "-e", "DISK_SIZE=50G",
                        "-e", "ARGUMENTS=-qmp unix:/storage/qmp.sock,server=on,wait=off -audiodev none,id=quiet -device intel-hda -device hda-duplex,audiodev=quiet", "--device=/dev/kvm", "--device=/dev/net/tun", "--cap-add", "NET_ADMIN",
                        "-v", f"{self.storage}:/storage", "-v", f"{HERE}:/oem:ro", "-v", f"{answers}:{answers_at}:ro", "--stop-timeout", "60", IMAGE], check=True)

    def serve(self, files):
        computer = self

        class Site(http.server.SimpleHTTPRequestHandler):
            def do_GET(self):
                if self.path != "/next":
                    return super().do_GET()
                computer.heard = time.time()
                try:
                    # Asking again before answering means that it never arrived.
                    body = computer.order or computer.asks.get(timeout=20).encode()
                    computer.order = body
                    self.send_response(200)
                except queue.Empty:
                    body = b""
                    self.send_response(204)
                self.send_header("Content-Type", "application/octet-stream")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_POST(self):
                body = self.rfile.read(int(self.headers["Content-Length"]))
                computer.order = None
                computer.answers.put(body.decode("utf-8", "replace").strip())
                self.send_response(200)
                self.send_header("Content-Length", "0")
                self.end_headers()

            def log_message(self, *_):
                pass

        class Server(http.server.ThreadingHTTPServer):
            def handle_error(self, *_):
                pass  # the computer went off in the middle of asking

        server = Server(("0.0.0.0", 8099), functools.partial(Site, directory=str(files)))
        threading.Thread(target=server.serve_forever, daemon=True).start()

    def ask(self, script, seconds=120):
        """Runs PowerShell on the computer as the system, and returns what it says."""
        while not self.answers.empty():
            self.answers.get()
        self.asks.put("$ProgressPreference='SilentlyContinue'\n" + script)
        return self.answers.get(timeout=seconds)

    def wait_until_on(self, seconds, stuck_after=None):
        end = time.time() + seconds
        since = time.time()
        while time.time() < end:
            if time.time() - since > 150:
                since = time.time()
                print(f"last heard from {time.time() - self.heard:.0f} seconds ago", flush=True)
                self.picture("waiting")
                if stuck_after and time.time() - self.heard > stuck_after:
                    # Now and then a machine inside a machine stops at its first picture.
                    print("it is stuck while starting, so it is switched off and on", flush=True)
                    self.heard = time.time()
                    self.told("system_reset")
            if self.asks.empty() and not self.order:
                self.asks.put("'here'")
            try:
                if self.answers.get(timeout=30) == "here":
                    return
            except queue.Empty:
                print(subprocess.run(["docker", "logs", "--tail", "2", "computer"], capture_output=True, text=True).stdout.strip()[-300:], flush=True)
        self.picture("never-came-on")
        sys.exit("the computer did not come on")

    def told(self, command, **arguments):
        """Speaks to the machine itself: its screen and its keyboard."""
        path = self.storage / "qmp.sock"
        subprocess.run(["sudo", "chmod", "a+rwx", str(self.storage), str(path)], check=True)
        with socket.socket(socket.AF_UNIX) as line:
            line.connect(str(path))
            talk = line.makefile("rw")
            talk.readline()
            for order in ({"execute": "qmp_capabilities"}, {"execute": command, "arguments": arguments}):
                talk.write(json.dumps(order) + "\n")
                talk.flush()
                while True:
                    answer = json.loads(talk.readline())
                    if "error" in answer:
                        raise RuntimeError(answer["error"])
                    if "return" in answer:
                        break

    def picture(self, name):
        try:
            self.told("screendump", filename="/storage/shot.png", format="png")
            subprocess.run(["sudo", "chmod", "a+r", str(self.storage / "shot.png")], check=True)
            shutil.copy(self.storage / "shot.png", self.pictures / f"{name}.png")
            # Small and in the log too, where it can be seen beside what happened.
            small, held = Image.open(self.storage / "shot.png").convert("RGB"), io.BytesIO()
            small.thumbnail((760, 760))
            small.save(held, "JPEG", quality=60)
            print(f"PICTURE {name.replace(' ', '_')} {base64.b64encode(held.getvalue()).decode()}", flush=True)
        except Exception as why:
            print("no picture:", why, flush=True)

    def key(self, *names, hold=100):
        self.told("send-key", keys=[{"type": "qcode", "data": name} for name in names], **{"hold-time": hold})

    def type(self, text):
        """Letters, numbers and dashes only."""
        for letter in text:
            name = {"-": "minus"}.get(letter, letter.lower())
            self.key(*(["shift", name] if letter.isupper() else [name]))
            time.sleep(0.2)

    def hold(self, name, down):
        self.told("input-send-event", events=[{"type": "key", "data": {"down": down, "key": {"type": "qcode", "data": name}}}])

    def restart(self, seconds=600):
        before = self.ask("(Get-CimInstance Win32_OperatingSystem).LastBootUpTime.Ticks")
        self.ask("shutdown /r /f /t 3")
        end = time.time() + seconds
        while time.time() < end:
            time.sleep(8)
            self.wait_until_on(seconds, 170)
            if self.ask("(Get-CimInstance Win32_OperatingSystem).LastBootUpTime.Ticks") != before:
                return
        sys.exit("the computer did not restart")
