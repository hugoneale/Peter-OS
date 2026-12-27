#!/usr/bin/env python3
"""Opens a program that is about to be published, and waits for it to say that it works.

    python scripts/opens.py CompanionDesktop.exe 0.18.0

It is asked in the way that the version before asks it on somebody's computer.
"""
import json
import os
import pathlib
import subprocess
import sys
import time

program, version = pathlib.Path(sys.argv[1]).resolve(), sys.argv[2]
folder = pathlib.Path(os.environ["LOCALAPPDATA"]) / "CompanionDesktop"
working = folder / "update/working.json"
working.parent.mkdir(parents=True, exist_ok=True)
for graphics in ([], ["--alternative-graphics"]):
    screen = subprocess.Popen([program, "--screen", "--window", "--trial", *graphics])
    until = time.time() + 180
    while time.time() < until and screen.poll() is None:
        if working.exists():
            said = json.loads(working.read_text())["version"]
            screen.kill()
            print(f"It opened and works. It says that it is version {said}.")
            sys.exit(said != version)
        time.sleep(0.5)
    screen.kill()
for log in (folder / "logs").glob("*"):
    print(log.read_text(errors="replace"))
sys.exit("It did not open.")
