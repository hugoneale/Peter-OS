# Starting Companion instead of Windows

For whoever is setting up the computer. There are two ways for Companion to open when
the computer starts. Both are in **Settings**, **Starting up**, both change one account
only, and neither is ever switched on by an update.

| | Start with the computer | Start instead of Windows |
|---|---|---|
| What opens | The normal desktop, with Companion on top of it | Only Companion |
| Start menu and taskbar | Behind Companion | Not there |
| Suits | Nearly everybody | Somebody who gets lost when anything else appears |

Start with the first. Change to the second once Companion has run well for a while.

## Before you choose the second

1. Keep another account with a password for yourself, and leave it as it is.
2. Join the internet, add the printer, and open once every other app that is needed.
3. Know the ways back below. Write the first one on paper beside the computer.

Windows 11 Home, 11 Pro and 10 Pro all do this. Windows only asks for the setting at
sign-in, so nothing changes until then.

## The ways back to normal Windows

- **Normal Windows**, always at the left in Companion.
- **Ctrl, Alt and Home together.** Works even when the screen has frozen. It asks first.
- **Another account**, or safe mode. Both always open the normal desktop.
- **Hold Shift while signing in.** Type the password and press Enter, then hold Shift for
  about ten seconds. Windows often misses it the first time. If Companion opens all the
  same, let go and hold Shift again straight away. If the computer signs in by itself,
  hold Shift from when it is switched on until the sign-in screen shows, and do the same
  there. Don't count on this one alone.

All of these are for now only: Companion opens again at the next sign-in. To stop that,
turn off **Start with the computer** in Settings, or in the Start menu open **Stop
starting Companion**.

If none of them can be reached: press Ctrl, Alt and Delete, choose **Task Manager**, then
**Run new task**, and type

    "%LOCALAPPDATA%\Programs\Companion Desktop\CompanionDesktop.exe" --stop-starting

then sign out and in again.

## What happens when something goes wrong

| What goes wrong | What happens |
|---|---|
| Companion stops | It opens again within a few seconds |
| It stops four times in two minutes | The version before opens. Without one, the normal desktop comes and stays. If a new version mends it, Companion opens on top of the desktop from then on |
| The screen freezes for a minute and a half | It is closed and opened again |
| The part that watches over Companion stops | It is opened again. The third time in ten minutes, the normal desktop comes and stays |
| A new version is bad | The version before opens, as [updates](updates.md) says |
| The program has been deleted or spoiled | Windows shows its normal desktop |
| Everything is stopped at the same moment, which takes Task Manager or a virus checker | The screen is empty. Switching the computer off and on mends it |

## What is different without the Windows desktop

| | |
|---|---|
| Internet, sound, brightness | In Companion, under **Settings**, **Internet, sound and screen** |
| Volume keys | Companion answers them |
| Magnifier, Narrator | Windows key and +, or Ctrl, Windows key and Enter, as always |
| Low battery | Companion says so at 15% |
| Memory sticks, cameras, printing | In Companion, as always |
| OneDrive and other programs that start with the computer | Companion opens them after 20 seconds, except those turned off in Windows |
| Windows updates | Still arrive. **Turn off** and **Restart** in Companion put them in |
| Messages that pop up from other apps | Not shown |
| The Windows Settings app | Does not open. Go to normal Windows first |
| Icons beside the clock | Not there |
| Changing between open windows | Alt and Tab |

## How this is known

`scripts/computer/try-instead.py` installs real Windows on a pretend computer, starts it
this way, and does each of the things in the second table to it. GitHub runs it on all
three kinds of Windows: **Actions**, **Try instead of Windows**.

Windows shows its own desktop when the program that it should start is missing, but
nothing at all when that program stops. So it starts a second copy of Companion that
only opens the first and waits (`crates/shell/src/guard.rs`).
