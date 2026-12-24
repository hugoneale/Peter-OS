# Roadmap

Small releases, each usable on its own.

| Release | What it adds |
| --- | --- |
| 0.2 (done) | Background, new menu, setup, realistic voice, talking, AI services, PIN, encrypted money records |
| 0.3 (done) | SafeSerf as a real browser, saved passwords, the AI reading web pages, a sign-in window for AI services, the new Home page |
| 0.4 (done) | SafeSerf drawn by Companion itself, one cookie notice, Claude, ChatGPT and Gemini, connected devices, photo albums, automatic backups to a drive |
| 0.4.1 (done) | Typing and pressing Enter in a new SafeSerf tab |
| 0.5 | Email inside Companion for BT, Gmail, Outlook, Yahoo and others, with several accounts to switch between |
| 0.6 | The print window, our own PDF viewer, "Is this a scam?" |
| 0.7 | Weather and a weather journal. News. Calendar and reminders, with what is coming up shown on Home. Simple photo editor |
| 0.7.5 | My Money as a full budget program, with large buttons to each bank's own website |
| 0.8 | Letters, spreadsheets and slides, on LibreOffice's engine behind our own simple screens |
| 0.9 | Trusted helper, video calls, and simple controls for Wi-Fi and volume |
| 0.10 | Add-on store with the first four guides |
| 0.11 | Pictures again: numbered pages, sections, folders, drag and drop |
| 0.12 | Smart search, and Home that turns into a conversation |
| Last | A full regression test of the whole app |

## Last of all: the full regression test

Until then each release checks only what it changes. When everything above is
finished, every function in the whole app is used the way a person would use it,
with a real mouse and keyboard, and must do what that person would expect:

- **Every screen and every button**, from a first start to turning off, at small
  and large screen sizes, at every writing size, and with the keyboard alone.
- **SafeSerf**: new tabs, typing, Enter, back and forward, scrolling, lists,
  sending and saving files, pop-up pages, cookies, passwords and printing.
- **Things going wrong**: no internet, a full disk, a drive pulled out, a wrong
  password, a damaged file, and the program closing unexpectedly.
- **Everything typed is kept**, and nothing is sent, deleted or paid for unless
  the user has said so.
- A report of what was tested, what was only simulated, and what has to be tried
  on a real computer with real accounts.

## A rule for the whole app

Everyday things open inside Companion. Files, PDFs, pictures, films, music,
documents, email and web pages never send anybody to another program, because a
strange window is the easiest way to get lost. Where something can't be opened
here, Companion says so plainly instead of opening another program unasked.

Connected devices come before backups because a backup needs somewhere to go. The
PDF viewer comes with the print window because both draw the same pages.

## 0.6 Our own PDF viewer

- **Opens inside Companion**, from My Files, Documents, SafeSerf downloads,
  devices, and later from email.
- **Contrast.** As printed, stronger writing, or light writing on a dark page.
- **Dyslexia.** A reading view sets the words again in the dyslexia friendly
  letters, with wider spacing and shorter lines, at any size.
- **Low vision.** The page can be made up to five times larger, and the reading
  view follows the size chosen in Settings.
- **Blind users.** Reads aloud a paragraph at a time and shows the place. Every
  paragraph and heading is there for a screen reader. A scanned page is only a
  picture, so Companion says that it can't read the words on it.
- **Printing.** One Print button, straight to our own print window.

## 0.4 Connected devices

**In My Files.** Anything plugged in appears at the top of My Files as a large
tile with its own picture and plain name, such as "USB stick, 12 GB free". It
appears by itself, and Companion says so. Opening it shows its files in the same
way as every other folder.

| Device | How it should work |
| --- | --- |
| USB sticks | Open, copy either way, "Safe to remove" |
| External drives | The same, and may be chosen for backups |
| SD cards | The same. If there are photographs, offer to copy the new ones |
| Photo and video cameras | Show photographs and films, newest first. "Copy new ones to my Pictures". Never deletes from the camera |
| Mobile phones | As for cameras. The phone has to be unlocked and must agree first, so Companion shows a picture of what to press, for Android and for iPhone |
| Discs | Data and photo discs open like a folder, music discs play. Films on DVD need extra software that Fedora does not include, so Companion says so plainly |

**Connected devices screen.** One list of everything connected, plugged in or
wireless: storage, printers, headphones, keyboards. Each has one obvious action
(Open, Safe to remove, Disconnect) and "Not working?" with short steps. "Connect
something new" searches for Bluetooth devices and printers and explains each step.

**Care needed**

- Nothing on a device runs by itself. Programs on it cannot be opened from Companion.
- Removing without "Safe to remove" gets a calm note about what may be missing.
- Erasing a device is not offered.
- A damaged or unreadable device is explained, never "repaired" by itself.

## 0.4 Photo albums

- An album is a real folder inside Pictures, so nothing is locked into Companion.
  "New album" asks for a name and makes the folder.
- Folders already in Pictures become albums by themselves, with their first
  photograph on the cover.
- The album's place is shown at the top, such as "Pictures › Christmas 2025", and
  each part can be pressed to go back.
- Add photographs by ticking them, then "Add to album", with the choice to copy or
  move. Moving can be undone.
- Rename an album. Removing one asks first, and the photographs stay in Pictures.
- Copying from a camera or phone offers a new album named after the date.

## 0.4 Automatic backups

Choose a drive once. After that, letters, pictures and the encrypted records are
copied whenever it is connected. Older copies are kept. Home shows a notice if no
backup has happened for a month. Restoring shows what will come back first.

## 0.7 Weather and a weather journal

- **The forecast.** Today and the days ahead from the Met Office, for a place the
  user chooses: temperature, chance and amount of rain, wind, humidity, and when
  the sun rises and sets. Each day has a picture, a word and the numbers, so
  colour is never the only sign. It can be read aloud.
- **My weather journal.** The user writes down their own readings for any day:
  temperature, rainfall, daylight hours, humidity and wind speed, with a note if
  they like.
- **Two daylight columns.** Recorded daylight hours are what the user saw. Real
  daylight hours are from sunrise to sunset, worked out from the date and place.
- **A table by date.** Pick a month or any two dates to see the readings in a
  table, with the highest, lowest, average and total rain.
- **Printing** the table goes to Companion's own print window, in large print too.
- **Without the internet** the journal still works. The forecast shows when it was
  last brought up to date.
- **A free key of their own.** Each person uses their own free Met Office key, which
  allows 360 requests a day, far more than one person needs. Companion opens the
  page, shows each step, and has a Paste button, as it does for the AI.

## 0.7.5 My Money, in full

- **The whole budget**: regular bills and income, savings goals, debts, what is
  left to spend, simple charts with the numbers beside them, and printing.
- **My banks.** The user picks their banks from a list, and each becomes a large
  button that opens that bank's own website in SafeSerf, where they sign in
  themselves. Companion never signs in for them, never moves money, and the AI
  still asks before it reads a bank's page.

## 0.5 Money and email lock themselves

- Money and email are encrypted without the user doing anything.
- They lock when the user leaves them, and after a short time unused. The time
  can be changed, and leaving can be made not to lock.
- A lock needs a PIN, so Companion asks for one when either is first opened.

## 0.7 News

- Headlines from BBC News and other outlets, chosen by the user, with a short
  summary, the time and the name of the outlet. The full story opens in SafeSerf.
- Larger writing, read aloud, and no adverts or pop-ups in the list.
- Each outlet's rules for using its headlines are checked before it is included,
  and again before Companion is sold.

## 0.6 The print window

One window for every print, whatever it came from.

- **Preview** of each page, at a size that can be read, with the number of pages
  and sheets of paper.
- **Where it came from**: "Printing from SafeSerf: bbc.co.uk", with that part's
  colour and picture.
- **Easier to read**: larger words, stronger contrast, black on white, no
  background, colours that people with colour blindness can tell apart, or
  patterns in place of colour. The preview changes at once.
- **Copies, pages, both sides, colour or black** as large buttons.
- **Printer**: the usual one is already chosen. Others show whether they are
  ready, out of paper or switched off.
- **Find a printer**: looks on the network and USB. Most printers from recent years
  need no extra software.
- **Help guide**: "What does it say on the front?" The make and model go into a
  SafeSerf window, opened at the maker's own support page where it is known. The
  steps stay beside it. A test page comes last.
- Stop printing is always on show while something is printing.

**Can it catch printing from other apps?** Yes, with a limit.

- *Fedora*: the package can add a printer called "Companion", set as the usual one.
  Anything sent to it opens this window first, then goes on to the real printer.
  The printing system calls a small program for each job sent to that printer.
- *Windows 11*: Microsoft has a supported way for an app to install its own
  printer and open a window when something is sent to it.
- *The limit*: an app that lets the user pick the real printer can still go straight
  to it. Hiding the real printers could stop that, but would make a fault much
  harder for a helper to mend, so it should stay a choice that is off to begin with.
- From other apps the pages arrive already laid out. Contrast, colour and overall
  size can change, but not the size of the words alone.

## 0.5 and 0.7 Notifications and upcoming

The panel is on Home from 0.3 and shows things about the computer. Email adds new
messages from people the user knows. The calendar adds appointments, birthdays and
medicine reminders for today and tomorrow. At most three show at once, the most
pressing first, and pressing one opens it. With a PIN chosen, Home shows how many
messages there are but not who sent them.

## 0.11 Pictures

- **Numbered pages** along the bottom, with Back and Next, instead of one long page.
- **Sections** by the folder the pictures are from, each with its name and place at
  the top, and by year.
- **Drag and drop** pictures onto a folder to move them, with Undo. Ticking and
  "Move to" does the same for anybody who can't drag.
- **New folder** wherever pictures are shown.

## 0.12 Smart search and Home

**The index.** Documents, letters and pictures are turned into numbers that stand
for what they mean, so the right one can be found from an ordinary question. This
happens on the computer, and the index is kept encrypted with the other records.
The AI never gets the index. It gets the few passages that answer the question,
after a yes.

- *"I want to see a photo of my grandson."* A person has to be named once, on one
  picture. After that Companion shows the ones it thinks are the same person, and
  each can be corrected.
- *"Can I see photos from 2015?"* Uses the date inside the picture.
- *"What was the price on my latest energy bill?"* The answer is on the left and the
  bill on the right, with the place highlighted.
- *"Can you organise photos of my children?"* Shows the folders it would make and
  what would go in each. Nothing moves until the user agrees, and it can be undone.

**Home** stays as it is until something is typed. Then it becomes a conversation
on the left, with the photograph, document or page it is about on the right. Back
to Home is always one press.

**Email and money** may be looked in from Home to answer a question, but only
after the user has said yes, and it asks every single time. They are never part
of the saved search index, and are locked again afterwards.

## 0.10 Add-on store

Optional paid add-ons, installed from a store inside Companion. The same kind of
content can still be reached free through SafeSerf.

- **Plant guide**: a wiki of plants, with help managing them through the seasons.
- **Cooking guides**: a large cook book people can add to, with easy printed pages
  for different levels of sight.
- **Technology guide**: understanding and managing the modern world.
- **Entertainment hub**: brings streaming services together.

What this asks of the code now: each place in the menu is one `Page` with its own
file in `crates/shell/src/pages`, and the AI reads only parts listed in
`context.rs`. An add-on should bring a page and its parts, and get nothing else.

## Before anybody else relies on it

Test with older people and with a screen reader, on real Fedora computers. Have
the PIN, passwords, SafeSerf and email reviewed by somebody independent. Run it on
Windows, where SafeSerf still needs its own page engine.
