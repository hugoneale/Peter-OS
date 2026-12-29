# Companion Desktop

A calm, full-screen desktop for people who find computers difficult. It opens
when the computer starts, and the normal desktop is always one button away.

Fedora comes first. Windows 11 is built from the same code.

## Get it for Windows 11

1. Download **[Companion-Windows.zip](https://github.com/hugoneale/Peter-OS/releases/latest/download/Companion-Windows.zip)** and open it.
2. Drag **Companion-Setup** out, for example onto the Desktop, and double-click it.
   Windows may say it "protected your PC", because the program has no shop
   certificate yet: press **More info**, then **Run anyway**.
3. Setup takes it from there, one short step at a time. It reads itself aloud, asks
   who Companion is for, looks at the computer, and says what it will do before it
   does anything.

The zip also has **Read me first**, a guide in large print for whoever is helping. No
administrator password is needed. Companion then fetches new versions by itself, and
goes back to the one before if a new one fails. Opening Setup again can mend it, change
it to a newer one, or take it off. How it works is in `docs/setup.md`.

Release 1 (version 1.0.0) is the full version. What was checked, and what was not:

- Every automatic test passed on a real Windows 11 PC and on Linux, and on GitHub's
  Windows machines before it was sent. Records saved by Release 0.5 (favourites,
  people and family tree, money, calendar and settings) opened unchanged.
- Letters, spreadsheets and slides are Companion's own now, with nothing else to
  install. They typed, saved, reopened and made PDFs on a real Windows PC. Files with
  passwords, and Arabic, Hebrew and Indian scripts, are not handled yet.
- Not yet tried on a real Windows PC with a real disc or camera: music CDs, film
  discs, home-made DVDs, and opening cameras and phones.
- Pictures that OneDrive keeps online show their name, not a small picture.

## Get it for Linux

Download **[Companion-Linux.zip](https://github.com/hugoneale/Peter-OS/releases/latest/download/Companion-Linux.zip)**,
unpack it and run `./install.sh` inside it. On Fedora the RPM below is better.

## Install on Fedora

    sudo dnf install ./companion-desktop-0.17.3-1.x86_64.rpm

Then open **Companion Desktop** from the app list. The first screen asks your
name, then what is hard for you, then takes you through reading, colours, voice, AI,
a PIN and starting up. It speaks from the start, and whoever can't see the screen can
press the space bar.

To remove it: `companion-desktop --uninstall`, then `sudo dnf remove companion-desktop`.
Letters and money records are kept.

## How it looks, and Companion itself

Every screen is laid out the same way: its name at the top left, its buttons at
the top right with the main one last, choices joined in one strip with a tick on
the one that is on, and pages to turn instead of long lists to scroll. New users
start on the Paper look: writing paper, ink, green book cloth and printed titles, in
the style of the 1940s. Daylight, Evening and Strong contrast are in Settings.
Whoever had other colours before Paper came keeps them, and is offered it once.
Somebody who already uses Companion keeps the look they have.

**Companion** is a face at the top of the menu. On Home it takes the whole page,
and on any other screen it opens as a panel at the side. It is always doing one of
five things, each with its own shape and its own word: ready, asking, listening,
thinking or speaking. Before it looks at money or email it asks, each time. Before
it adds a reminder it shows what it understood. When it does not follow, it says
so, and offers what may have been meant.

With the keyboard, **F6** goes between the menu, the page and Companion, **F8**
reads the page aloud, and **Escape** closes a pop-up.

The AI companies are shown by name, first letter and a colour. Their logos are
not used, because that needs each company's permission.

## Internet (SafeSerf)

Our own web browser, drawn by Companion itself. Pages, scroll bars, lists and
questions are all part of the Companion window, whatever browser or settings the
computer has. The engine that works out the page is WebKitGTK, the one GNOME Web
uses, which Fedora keeps safe with updates. It runs as a separate program with no
window of its own, so a bad page cannot take the desktop down with it.

- **Cookies** are asked about once, in Companion's own words. After that the
  questions websites put up are answered for you. Where a website offers no way to
  say no, you are told.
- **"Are you a robot?"** is always answered by the user, on the page. If a website
  asks again and again, a line above the page offers to let the check remember the
  user with a cookie, on that website only, or to open the page in Chrome (or, without
  Chrome, in the browser that the computer has). Cookies
  of advertisers stay blocked there. The first page of Internet can take it back.
  Some checks may still refuse it, because websites decide for themselves.
- Always asks for the protected version of a site. A link to one without it opens
  only after a warning. A site with a faulty certificate cannot be opened.
- Stops at addresses that imitate well-known names, and warns about pages that
  claim the computer is infected. It will not catch everything.
- Saves documents and pictures only. Programs are refused.
- **Save** puts a page in the favourites grid. The cross on a tile removes it.
- Passwords are offered to be kept after signing in, encrypted, and filled in only
  on the same website and only when asked. The AI never sees them.
- **Ask** lets the AI read the words on the page. Banks, email, and sites that have
  been signed in to need a yes first. Pictures of pages are off until turned on in
  Settings, and need a yes each time.
- If a page stops it, it starts again by itself and brings the pages back. If that
  happens three times in five minutes, it closes them so you can carry on.

### Shopping

The start page has a **Shopping** side, also one press away beside **New tab**, or by
saying "go shopping" or "open Amazon".

- **Six shops**: Amazon, Argos, Sainsbury's, Tesco, Morrisons and eBay, by name, first
  letter and a colour. Their logos are left out, because they need permission. Type what
  you want first, and each shop opens with its own search done. Each opens only at the
  address written in `crates/core/src/shopping.rs`, never through a search.
- **My details**: name, address, telephone numbers, email and date of birth, typed once
  and encrypted in the vault like the passwords. They lock with the PIN. The AI never
  sees them, and has to ask before it looks at a page they have been put in.
- **Filling in a form**: when a page asks for these, a line above it offers to fill it in.
  First everything that would be sent is shown, with the name of the website, and
  any of it can be left out. Boxes that have something in them already, and boxes that
  can't be seen, are left alone. The page's own button is never pressed.
- **A strong password** can be made for a new account. It is kept in My passwords as
  it goes in.
- Card numbers are never kept or filled in. Forms in a frame of another website,
  and pages without https, are not filled in either.

On Windows the shops open in Microsoft Edge, and My details is not shown there, because
filling in a form needs our own page engine. Edge has a form filler of its own.

## Letters, spreadsheets and slides

Documents opens and makes Word, Excel and PowerPoint files inside Companion. The
editors are Companion's own, with their own letters, so no other office program is
needed and they are the same on Windows and Linux.

- Everything saves by itself in **Companion Documents**, two seconds after the
  last change. A file is only written over when the new one is complete.
- The first time an older document is changed, a copy is kept as it was. **More**
  has "Put it back as it was when I opened it". The last 20 copies are kept.
- Nothing hidden inside a document can run, and nothing is fetched for it from
  the internet. Kinds of file made to carry programs, such as .docm, are not opened.
- Words are offered while typing, and **Spelling** goes through the ones nobody
  knows. Both use your own dictionary.
- Documents with a password can't be opened here yet.
- Older kinds of file (.doc, .xls, .ppt, .odt, .ods, .odp and .rtf) open too. When
  one is changed it is saved as a new document beside it, and the old one is never
  touched. Charts and comments in these are not carried over.
- What an editor can't show or change yet, such as SmartArt, is kept in the file.
  Headers and notes are shown, but can't be changed. Arabic, Hebrew and Indian
  scripts are not drawn properly yet.

### Without the mouse, or without looking

With **Read out what I point at** switched on in Settings, each move and each change
is said: letters, words, boxes, headings, places in a table and things on a slide.

| Keys | What they do |
| --- | --- |
| F9 | Says where you are, or what is marked |
| Ctrl and Tab | Goes from the page to the buttons |
| Ctrl and the arrow keys | A word or a paragraph at a time |
| Shift and the arrow keys | Marks words or boxes |
| F2 | In a spreadsheet, changes what is in the box |
| Ctrl with Page Up or Page Down | The sheet or the slide before, or the next |
| Tab, then Enter, then Escape | On a slide: the next thing, change its words, finish with it |
| Arrow keys on a slide | Moves the thing that is chosen. With Shift, changes its size |

## Email

Companion's own email, for almost any address. It works out the settings from the
address, checks that both reading and sending work, and only then keeps it.

| Address | How you sign in |
| --- | --- |
| BT, Sky, TalkTalk and most others | Your ordinary email password |
| Gmail | **Sign in with Google**, once Companion is registered, or an app password |
| Yahoo, AOL, iCloud, Virgin Media | A separate password they make for you. Companion shows the steps |
| Outlook, Hotmail, Live | Microsoft's own page, once Companion is registered |
| Work, club or family names | Looked up. If that fails, choose Google, Microsoft or type the settings |
| Proton Mail, Tuta | Not possible. They only let their own programs in |

- The list is on the left and the email that is open is beside it. In a narrow window,
  or with large writing, one is shown at a time.
- One press changes between addresses, or shows them all together. **My addresses**,
  under the list, changes or adds one.
- An email from a name that does not go with its address says **May be a scam** in the
  list, before it is opened. Only the name and address are looked at for this.
- **Add to calendar** opens the calendar with what the email is about filled in. The day
  and time are left for you to choose. **More choices** has the rest, such as sending it
  on or moving it.
- **Add to favourites** gives an email a star, and **Favourites** above the list shows
  them all together, from every folder. One that is moved keeps its star, even if it was
  moved on a phone. One that is deleted loses it. The stars are kept encrypted on this
  computer, and are not the same as stars in Gmail or on a phone.
- New email appears by itself, usually within a second or two of arriving.
- Your emails stay with the email company. The newest ones are also kept here so that
  they open at once, always encrypted, up to 200 MB for each address. They are not in
  backups, and removing an address removes them. Accounts, the people you write to
  and unfinished emails are kept encrypted as well.
- With a PIN, leaving Email locks it, so it stops looking until you come back.
- Pictures from the internet are never fetched, so senders can't tell it was opened.
  Links say where they really go, and open in Internet after a question.
- Signs of a scam are listed at the top. **No signs does not mean an email is safe.**
- `companion-desktop --check-email` says which email companies this computer can
  reach. It signs in to nothing.

To let people sign in on Google's and Microsoft's own pages, see
`docs/email-sign-in.md`.

## My Money

- **This month**: what is free to spend, what came in, what went out and the bills
  still to come, with the budget, those bills and the newest things written down beneath.
- **Regular payments**: Companion asks when each is due, or writes it down by itself.
- **Budget** for the month and for each kind of thing. **Savings** with a goal.
- Every amount comes from the same sum, wherever it is shown or said. Bills still to
  come this month are already taken off what is free, and counted in the amount for their
  kind. A bill left over from last month is counted in last month. If the separate amounts
  come to more than the monthly budget, one press makes the budget match them.
- **Looking back** over six months, with a printed copy of any month.
- **Open my bank** lists your banks, and opens the bank's own website beside the budget. Nothing passes between
  the two. Companion never signs in, never keeps the bank password and never moves
  money. Leaving My Money closes the bank.

## Is this a scam?

In Help, in every email, on warnings in Internet, or by asking for it. It looks for
common tricks on this computer, without AI, and says what to do next. It never says
that something is safe. Nothing typed there is kept.

## Weather and News

Both open from Home, or by asking for them.

**The forecast** is free and needs no account or key. Choose your town once, and it
comes by itself. It shows now, the next day hour by hour, and the days to come,
with rain, wind, humidity, sunrise and sunset. Press a day to see more. In Britain it
gives the amount of rain, and not the chance of it.

It is based on data from MET Norway, the Norwegian weather service, which covers
the whole world, under the licence [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
They are told where your town is, to about a kilometre, and as with any website
they see your internet address. They are not told who you are.

If you would rather have the Met Office's own forecast, press **Another place**,
then **Use the Met Office instead**, and add a free key of your own. It is kept in
the computer's password store and is only ever sent to the Met Office. If the Met
Office does not accept it, the free forecast is shown instead.

Your town can be chosen without the internet from sixty larger towns. Anywhere
else is found by postcodes.io, which gets only what you typed.

**My weather journal** is yours, and does not need the internet. Write
down the temperature, rainfall, daylight, humidity and wind for any day. The
table shows the daylight you recorded beside the real daylight, which the
computer works out from the date and your town. Choose the dates you want, and
Print gives a proper table. In very large print it becomes a list.

**News** shows headlines and short summaries from BBC News, The Guardian,
Sky News and The Independent, whichever you choose. The full story opens on
their own website in Internet. Their terms allow this for personal use only.

## Calendar and reminders

Open it from Home. Type what is on in your own words, such as "dentist on Tuesday
at 2:30" or "bins every Monday", and check what was understood before saving. The
same works in the box on Home: "Remind me to ring Susan tomorrow at 3".

Companion says what it understood and asks if it is right. While talking, "yes please",
"no" or "change it" is enough, without any AI.

A reminder is spoken, and stays on the screen until you answer it. Medicine and
things to do can be ticked off, or put off for ten minutes. If another program is
open, the floating Home button turns yellow and says Reminder. Reminders need
Companion to be running: one that was missed is given when it starts again, for
up to twelve hours. **Do not rely on it alone for medicine that matters.**

The calendar stays on this computer and is not locked by the PIN, so that
reminders work. It does not read Google or Outlook calendars.

## Contacts, video calls and a helper

Open Contacts from Home or the list on the left. It is an address book: names down one
side, and one person's page beside them with their number in very large writing. For each
person keep any of these: mobile and home phone, one email address or more, where they
live, who they are to you, how they are related to others in the list, their birthday
and a link to a video room. Type part of a name, a number or a town to find somebody.
People kept under My people in an older version are already there.

* **Who they are to you** is a list to choose from: family, friends, neighbours, the doctor
  and so on, with "Something else" to type anything that is not on it. For a grandchild,
  an in-law, an aunt or a cousin it then asks whose, with the likely people as buttons,
  and that puts them in the right place on the family tree. `KNOWN_AS` and `whose` in
  `crates/core/src/family.rs` are the list and the questions.
* **Birthdays** go in the calendar by themselves, with a reminder the day before that can
  be changed there. The year may be left out. A birthday typed in the calendar earlier is
  used, and not put in twice. Taking somebody out takes their birthday out.
* **Email** offers contacts in the To box. "More choices" beside an email adds whoever sent it.
* **Calendar**: say who something is with. "Lunch with Anna" finds her by itself, and the
  reminder has a button to reach her.
* **On Home**, "What is Anna's phone number?", "When is Tom's birthday?", "Email Susan" and
  "Call Anna" are answered on this computer, without AI.

**Family tree** at the top of Contacts draws the same people as an old-fashioned chart,
worked out from who each person is ("Daughter", "Tom's wife"). Press anybody to see
their number, "Add family" to add somebody, and "Another family" for a friend's tree.
Somebody who has died is shown with their years on the tree, and nowhere else: not in
the list, the birthdays or the email suggestions. A face that has a name in Pictures is
their portrait. In very large writing the tree is one person at a time. "Print" makes a
framed page for the wall. `crates/core/src/family.rs` decides who stands where,
`crates/shell/src/tree.rs` where that is on the screen and on paper.

Contacts stay on this computer and are in the backups. Like the calendar they are not
locked by the PIN, so that a number is there when it is needed. The AI is not shown them,
though the calendar it may ask to see has the names on birthdays. Companion can't dial or
send text messages, and does not read Google or Outlook contacts.

**Video calls** use a room link that the family makes once and sends: Google Meet,
Zoom, Jitsi, Whereby, Microsoft Teams or FaceTime links are recognised, and nothing
else is given the camera. FaceTime links usually need Chrome. The call opens on the whole screen in Firefox (or Chrome),
with settings used only for calls. It says that the camera and microphone will be on
before it starts, and the floating Home button leads back to "End the call".
Companion can't ring somebody: press "Email Anna that I am there", or phone first.

**Asking for help.** Mark one person or more as a helper. "Ask Anna for help" writes
an email that says what is wrong and, if you like, how the computer is: its version,
internet, sound, disk space and backups. You see all of it before it goes, and it
never holds money, emails or passwords. A helper who is beside you will find the same
under "How this computer is". Nobody can see or control the screen from far away.

## Asking on Home

Type or say something on Home and it becomes a conversation, with the photographs,
document or plan it is about on the right. **Back to Home** ends it. These are answered
on this computer, without any AI service:

* "What was the price on my latest energy bill?" finds the newest one by what it means,
  not only by its name, says the amount and marks the place on the page. If the words
  beside the amount don't say that it is what has to be paid, Companion says it isn't sure.
* "When is my eye appointment letter for?" reads out the line that answers, with the letter beside it.
* "Photos of my grandson", "photos from 2015", "Tom last summer". Open a picture, press
  **Who is this?** and give a face a name once. **People** in Pictures shows who has been
  recognised, and wrong ones can be taken out.
* "Organise photos of my children" shows the folders it would make. Nothing moves until you say yes, and Undo puts it back.
* "How much have I spent on food?" and "Did I get an email from the surgery?" ask before
  looking, every time, and lock again afterwards. Email and money are never part of what is learnt.

**One search for everything.** Type anything else, such as "energy", "teeth" or
"daughter", and Home lists what suits: files and what is inside them, people, the
calendar, the weather journal, favourite websites, guides you added, puzzles, lessons,
settings and Companion's own screens. It goes by meaning, so "power bill" finds
"Electricity bill March" and "wallpaper" finds the background setting. Words that are only
begun, or spelt wrong, still work. A document opens beside the list with the place marked.
My Files does the same with what is typed there.

No AI service is needed or asked. Nothing new is kept for it: it looks at what is there at
that moment. **Email and money stay locked.** Under the list are "Look in my email" and
"Look in my money", which ask first and lock again, "Search the internet", and "Ask"
with the name of your AI if one is connected. Names, places, days and relations only match
themselves, so Linda is never an answer to Susan.

What is learnt from documents and faces is worked out in the background, at half speed,
and kept encrypted in Companion's own folder. The key is beside it, so it is as private as
the documents themselves. **Settings, Privacy and PIN** switches each part off or forgets it all.
Looking for faces is off until you agree.

If an AI service is connected, it never gets this index. When it needs something from a
document, you are told which documents and asked, and it gets up to four short passages.

Limits: letters scanned as pictures have no words to read. It can't tell what else is in a
photograph, such as a dog or a boat, and goes by names, folders, dates and people. Faces
seen from the side, or of small children who have grown, are often missed. On Windows,
documents in PDF are found by name only for now.

## Hobbies: the store and its guides

Open Hobbies from Home, look inside a guide, and press Add it.

- **Plant guide**: 24 plants and garden jobs. Press "I grow this" on yours, and "Jobs
  for" each month shows only what they need.
- **Cook book**: 18 recipes for as many people as you like. "Cook with me" shows one
  step at a time in very large letters. "Add my own recipe" keeps yours with them.
- **Technology guide**: QR codes, the cloud, scams, the landline change and more.
- **Entertainment hub**: what each service has and costs. Television, films and music
  open on the whole screen in Firefox, because SafeSerf can't play what the big
  services lock. They have no camera or microphone there. Some need a helper to add
  Fedora's extra video codecs.

Everything can be printed or read aloud. "A recipe for banana bread" and "how do I
grow roses" work on Home. The words were written for Companion and are general
advice: always read packets for allergies. A guide is only words, and can't run
anything or see your files, email, money or passwords.

**No shop is connected yet.** Everything is free while Companion is being tested, and
no payment can be taken. Selling them needs a payment company and prices first.

## Internet, sound and screen

In Settings. It finds Wi-Fi networks, joins them with their password, and forgets them.
The password is given to Fedora and Companion does not keep it. Sound and brightness
have large buttons, and "louder", "turn the sound off" or "Wi-Fi" work in the box on
Home. Networks for an office or college need a helper and Fedora's own settings.
Brightness works on a laptop's own screen, and not on most separate monitors.

## Pictures

**All**, **Favourites**, **Folders**, **Years** and **People** are ways to look at the same pictures, a
page at a time with numbers along the bottom. The year is the camera's own date where
the picture has one, then a date in its name, then when the file last changed.

Drag a picture onto a folder beside them to move it. Or press "Choose some", tick
them, and press "Move to". "Undo that" puts them back. "New folder" makes one inside
Pictures, and removing a folder keeps its photographs. With large writing or a small
window the folders are not beside the pictures, and "Move to" does the same.

Open a picture and press **Add to favourites**, or press "Choose some", tick several and
press it once for all of them. A star shows on each one. Taking the star away never
deletes the picture. A picture moved inside Companion keeps its star, and one moved in
another program loses it.

## Favourite documents

In **Documents**, press the star beside a letter, a spreadsheet or slides. **Favourites**
shows all three kinds together.

## Looking at a picture

Open a picture and use **Previous**, **Next** or the arrow keys. **Closer** and **Further
away** also work with + and -. **Fill the screen** shows only the picture, and Escape
comes back. **More choices** has a slide show, printing, the background, and **About
this picture**: when it was taken, its size, the camera, how large it prints well, and
whether the camera wrote down where it was taken.

## Changing a picture

Open a picture and press **Change this picture**. It says in words whether the picture
is dark, pale, dull or sloping, and a few plain tools are there: **Easy** ("Make it
better for me", "Make it level for me", brighter, more colour), **Turn**, **Cut** and
**Words**. **More tools** has the rest:

- **Light** and **Colour**: exactly how much, from -100 to 100, of brightness, exposure,
  contrast, bright parts, dark parts, dark edges, colour, warmth, green to pink, and
  sharpness.
- **Looks**: 15 ready-made ones, each shown on the picture itself, and how much of it.
- **Lamps**: up to three lights, put where you press.
- **Mend**: brush over something to rub it out, or press on red eyes.
- **Background**: blurred, one colour or taken away. Companion finds the person or thing
  from its colours and edges, which can go wrong, such as with hair. Brush over the part
  it got wrong.
- **Draw**: pen, highlighter, line, arrows, ring and box. Cut has set shapes as well.
- **Size**: smaller for email, or up to four times larger, and the kind of file. Larger
  is smoother, but no new detail is invented.

Everything can be undone, one step at a time, and put back. "See before" shows the
picture as it was. Your own picture is never changed: the new one is saved beside it,
with its date and camera. The place it was taken is left out of the new one.

All of it works without a mouse. Each amount is a slider with a name and a number for
screen readers: arrow keys move it by 1, Page Up and Page Down by 10, and Home puts it
back. On the picture the arrow keys move a cross, Companion says where it is, and Enter
presses there. A line or a brush starts with one Enter and ends with the next.

Nothing is sent anywhere and no other program is needed: it is all in `crates/picture`.
Changing a picture into a painting with an AI, which Windows can do with a Microsoft
account, is not here. iPhone pictures ending in HEIC can't be opened yet.

## Locking

With a PIN, Email, My Money and saved passwords lock as soon as you leave them, and
after two quiet minutes. An unfinished email is kept first. Both can be changed in
**Settings, Privacy and PIN**. Without a PIN they are still encrypted, but anybody
using your computer account can open them.

## Reading and printing documents

PDFs, letters, spreadsheets, slides and pictures open inside Companion: as printed,
or as words only, in stronger or dark colours, with wider spacing, or read aloud.
**Print** opens Companion's own print window, which shows the paper first and can
make a large print copy.

## My Files

- Companion looks in Documents, Pictures, Downloads, Desktop, Music and Videos, all
  of OneDrive, the old folders that OneDrive leaves behind, the Public folders, and
  folders with names like those on other drives inside the computer. On Linux it also
  looks at a Windows disk that is open. **Where I look** shows each place and how many
  files are in it, switches one off, or adds another.
- The list is kept in secret code between starts, so files are there at once. After
  that only folders where something changed are looked in again.
- Pictures that OneDrive only keeps online show the small version if Windows gives
  one, and otherwise their name and "Kept online". On the one computer this was tried
  on, Windows gave none. Opening one downloads it.
- It does not run as an administrator, and does not need to. Files that belong to
  somebody else's Windows account stay private to them.
The kinds are down the side, each with how many there are: everything, documents,
pictures, music, films and downloads. Typing a word looks in all of them,
by name, by meaning and by what is inside documents.

## Connected devices and backups

- Anything plugged in appears at the top of **My Files**. **Connected devices**
  lists everything, with Safe to remove and help if something is not working.
- **Settings, Backups** copies Documents, Pictures and the locked records to a
  drive you choose, once a day while it is plugged in. Older copies are kept in
  `Companion Backup/Older copies` on the drive. The files there are ordinary
  files, so they can be opened on any computer.
- A camera or phone opens at its pictures, newest first, and one button copies the
  ones that are not in Pictures yet. Nothing on it is ever changed or deleted. A
  phone has to be unlocked, and asks on its own screen first. On Windows this uses
  Windows' own part for cameras and phones, opened for reading only. Pictures in a
  camera's RAW format are not shown or copied.
- On Fedora, phones and cameras need `gvfs-mtp`, `gvfs-gphoto2` and, for iPhones,
  `gvfs-afc`. Fedora Workstation has these already.

## The realistic voice and talking

Press **Talk**, or Settings, **Voice and talking**. The voice and hearing files are
downloaded once (461 MB, or 495 MB on Windows, from the sherpa-onnx project on
GitHub) and checked against fixed fingerprints. On Windows the extra is the speech
library itself; if the computer will not load it, the Windows voice and hearing are
used instead. After that, speech works without the internet and
sound never leaves the computer. A talk ends with the button, by saying "goodbye",
or after three quiet minutes. It does not listen while it is speaking.

To try sound on its own:
`cargo run --release -p companion_voice --example check -- ~/voice-test`

With the files already there, `--example check-voice -- ~/voice-test` needs no
microphone: it says a sentence into a WAV file and writes down what it hears in it.

Voices: Kokoro (Apache 2.0). Hearing: Moonshine and Silero (MIT).

## AI

Settings, **AI assistant**. "Get a key from Groq" opens Groq in a window inside
Companion; sign in, make a key, press its Copy button, then **Use this key**. If you have
copied a key already, **Paste my key** does the rest. AI is off until somebody
chooses it.

| Service | How to connect | Cost |
| --- | --- | --- |
| Groq | Key | Free to start |
| ChatGPT | Sign in | Uses your own Plus or Pro plan |
| Claude | Key | Paid as you use it. Starts with Claude Opus 5.6; smaller, cheaper models are in the list |
| OpenAI | Key | Paid as you use it |
| Gemini | Key | In the UK and Europe Google allows only keys with billing turned on |
| OpenRouter | Sign in or key | Some models are free |
| Ollama | Nothing needed | Free, runs on this computer |

"Add another service" takes any other address that works like OpenAI's.

Signing in with ChatGPT follows [OpenAI's rules](https://developers.openai.com/siwc/token-sharing-open-source)
for programs that run on the user's own computer. Before Companion or its add-ons
are sold, OpenAI has to agree through the form on that page. Until then it can be
taken out by removing one line, `chatgpt`, from `crates/ai/src/services.rs`.

These services are reached with one small shared piece of code rather than each
company's own kit, because the same conversation has to work with all of them.

- Short, familiar requests never reach the AI. They are free and stay here.
- The AI is told the name of the open screen and a list of parts it may ask for.
  Letters, file names, private web pages and money totals are sent only after a yes, each time.
- It can use only the actions in `crates/ai/src/tools.rs`. None of them can run a
  command, send anything or move money.
- Conversations are kept in memory only. Keys go in the GNOME keyring, or in a
  file only this user can read if the keyring is missing or locked.

## Size, spacing and pop-ups

Settings, **Size and reading**. The writing, the whole screen, and the space
between things each have their own size, and can be nudged a little at a time.

Screens are laid out in blocks that use the width there is, and move by themselves
when the window is small or everything is made larger. Forms, folders and choices
open in a pop-up over the screen, one at a time, with Close or Back always in the
same place. Closing a form in My Money by mistake keeps what was typed: press
**Carry on**. In a very narrow window the menu becomes one **All places** button.

### What the AI knows, and other services

**What it knows now** shows two lists. The first is what the AI is told with every
question: the day, and which screen is open. The second is what it has asked to
look at. What was in those things is dropped as soon as the answer has been given.

**Services it may use** connects other services by MCP, the Model Context Protocol,
such as a calendar or a library. Type the service's MCP address, and a key if it
needs one. Companion shows exactly what would be sent and asks before every single
use. Anything that may change something starts switched off. Services that need a
sign-in page can't be connected yet.

## Help for whatever is hard

Setup asks **What is hard for me**, and more than one can be chosen: seeing small
things, seeing the screen at all, hearing, remembering or making sense of things,
keeping my hands steady, using a mouse or a keyboard, speaking, reading, or computers
themselves. Each turns on the settings that help, and only those. The same list is in
Settings, where pressing one again takes it back. Nobody else sees anything new on Home.

- **A simpler Home** says the day and the time in words, shows the one thing that is
  next, and has up to six large buttons that never move. The list on the left holds the
  same few places. Help, then Settings, brings back everything.
- **Help now** (Alt and H) shows 999, 111, the people marked as helpers with their
  numbers in large writing, and what to tell whoever comes: address, allergies,
  medicines and so on. It can be read aloud, or printed for the wall. **Companion can't
  ring anybody, can't notice a fall, and tells nobody that this was opened.**
- **Talk with somebody beside me** writes down what they say in very large letters, and
  says or shows what is typed. There are ready-made phrases to press. It needs the voice
  download. It gets words wrong, so ask for anything about medicine or money in writing.
- **Light for reminders**: the edge of the screen lights up slowly, far below the speed
  that can bring on a fit.
- **Where I put things**: "I put my keys in the blue bowl" and "where are my keys?" work
  on Home. "Did I take my tablets?" answers from what was ticked off, and says when. It
  only knows what was ticked, and **if it isn't sure it says not to take another one**
  before asking a pharmacist or 111.
- **Everyday jobs**, such as going out, are shown one step at a time. A helper can write more.
- **One button**: every choice lights up in turn, a row first and then the things in it,
  and the space bar, Enter or a switch that types one of them presses it. It may not
  reach everything inside a website.
- **Keyboard on the screen**, in Settings under Typing and words, for pressing letters
  with the mouse, by resting, or with one button.

| Keys | What they do |
| --- | --- |
| F1 | Says where you are. Twice shows all the keys |
| F6 | Goes round the menu, the page and Companion |
| F7 | Says the last thing again |
| F8 | Reads the page, or stops |
| Alt and H | Help now |
| Alt and a number | That place in the list on the left. 1 is Home |

These were tried with stand-ins for the microphone and for a person, and not yet by
somebody who is blind, deaf or uses a switch.

## Seeing, moving and reading

**Read this page**, or F8, reads any screen aloud from where you are, marks the
place, and moves the page along. It works on websites too.

Settings, **Seeing, moving and reading**, has help that works on every screen:

- **Read out what I point at**, or move to with the Tab key.
- **Reading band**: everything is darker except the lines around the pointer.
- **Steady my presses**: a shake of the hand does not press twice.
- **Press by resting**: hold the pointer still, and a ring shows when it presses.
- **Size of the pointer**, up to three times as large.
- **Colours of websites**: stronger, or light on dark.

In Internet, **Words** shows only the words of a page, in your own letters and
size, with its links as buttons. Screen readers such as Orca are told what is on a
web page: its headings, links, buttons and boxes. What is in a password box is never
read out or passed on.

## Typing

Click any box and it opens large, above everything, with **Close** and a button
that does what the Enter key does. Boxes on websites open large too, apart from
passwords and card numbers.

- **Words** are offered while you type. Press one, or press Tab for the first.
  When nothing is offered, Tab goes on to the next box as usual.
- **Searches** also offer what you looked for before, your favourites, pages,
  files and people. Press the cross beside one to have it forgotten.
- **Spelling**: a word I don't know is underlined in letters and emails. Click on
  it for better ones, or press **Add to dictionary**. **Check spelling** goes from
  one to the next.
- **My dictionary** is in Settings, **Typing and words**. It is one list for
  everything.

All of this stays on the computer, and nothing is learned from what you write.
Searches of your email are never kept. **Ideas from the internet** is switched off
until you ask for it, because it sends what you type to DuckDuckGo as you type.

## The PIN

Money records and saved passwords are always encrypted, and loaded only while they
are being used. With
a PIN they also need the PIN, or the recovery code shown when it was chosen.
Without one, the computer's own sign-in is the only protection. A short PIN stops
other people using this computer. It would not stop an expert who had copied the
files and had time to try every number.

## Music and films

**Music and films** is on Home. It shows what is in the Music, Videos, Downloads and
other usual folders, with a picture from each film, and plays files from a stick or a
disc when they are opened in My Files.

**Music discs.** Put a CD in and it shows at the top of My Files, and in Music and films.
Opening it lists the songs with how long each is, and **Play the whole disc** goes through
them in order. Saying "play the disc" does the same. Songs have their names when the disc
carries them, which many do not, and are otherwise called Song 1, Song 2 and so on. On
Windows the sound is read from the drive by `crates/disc`, ten seconds ahead, and a scratch
is passed over in silence. On Linux, GNOME's own file service reads it.

* Large controls with a sign and a word: start again, back 10 seconds, pause, on 30 seconds, next.
* **Carry on with** lists what was left in the middle, and each goes on a few seconds before that.
* **Words** shows subtitles, from inside the film or from a `.srt` or `.vtt` file beside it, in three sizes.
* **Clearer voices** brings speech forward and holds back rumbling and bangs.
* **More choices** has slower speech without a deeper voice, a brighter picture, another
  language or a described picture when the film has one, and stopping after 15, 30 or 60 minutes.
* **Fill the screen** hides its controls after five seconds. Any key, touch or movement brings them back.
* Say or type "play some music", "play the hymns", "pause", "next song" or "stop the film" anywhere.
  A film waits when another page is opened. Music goes on. Both go quiet while Companion speaks.

**Film discs.** DVDs that are not locked, such as family films made at home, play inside
Companion with nothing else to add. Opening the disc lists its films, and each goes on from
where it was left. `crates/disc` finds them, and `crates/player/src/film` unpacks the picture
and the sound. The disc's own menus and its words are not shown.

Locked discs are played by VLC, a free program that a helper adds from
https://www.videolan.org and opens once to answer its first question. Companion then shows
**Play the film** when the disc is opened, and the film fills the screen. Most shop-bought discs
are locked, and Companion itself does not unlock them. VLC from its own website plays most DVDs.
Many Linux versions of VLC leave that part out. Most shop-bought Blu-ray discs do not play. In the
UK, the law restricts unlocking discs, so adding VLC is the helper's choice.

Fedora leaves out the parts for
some kinds of film. If one won't play, a helper can follow Fedora's own guide:
https://docs.fedoraproject.org/en-US/quick-docs/installing-plugins-for-playing-movies-and-music/
On Windows this is not ready yet, and music and films open in the usual program.

## Watch: television, films and videos

Watch finds a programme in every service somebody has, from one box. It is off until
it is turned on, in Settings under Television and films, or by asking for something to
watch. Then it is in the list on the left.

- Services: BBC iPlayer, ITVX, Channel 4, 5, YouTube, Disney+, Netflix, Prime Video and
  Facebook videos. Press the ones you have.
- Type a name, or a name with a series and episode, such as "Vera series 3 episode 2".
  Each programme has its pictures, what it is about, its series and its episodes.
- **Carry on watching** remembers the programme, the episode and how far it got.
  **You might like** picks from what is on British television today, going by the sorts
  of programme watched before. That is worked out on this computer.
- "Watch Call the Midwife", "carry on watching" and "suggest something to watch" can be
  typed or said anywhere, and the AI can do the same. What is half watched is first on
  Home under Carry on with. The AI asks before it is told what somebody watches.
- While a programme is open, large buttons stay on top of it: Home, Pause and More, which
  has back, on, quieter and louder. Home closes the programme and keeps its place.

**What it can't do.** These services lock what they show, and none of them lets another
program play it. So the programme plays in the service's own page, on the whole screen,
signed in as the user, and Companion's buttons are on top. How close it opens depends on
the service:

| Service | Opens at |
| --- | --- |
| BBC iPlayer | The episode, when iPlayer has it. |
| YouTube | The video, at the place it was left. |
| The others | The programme's own page when that is known, or else the service's search. Companion says which series and episode to choose there. |

Subscriptions, accounts and the TV licence are the user's own.

What leaves this computer: the words of a search go to TVmaze, which has the list of
programmes and most pictures. TVmaze shares its list under
[CC BY-SA](https://creativecommons.org/licenses/by-sa/4.0/). To find an episode, its
page on iPlayer is opened once. No one is told the user's name. What was watched stays
in `watch.json`, which is in the backup and is not locked by the PIN.

Two keys are optional, and free. A helper can add them in Settings:

- **The Movie Database** adds films, with their pictures and which service has them. Its
  free key is for personal use only.
- **YouTube** shows its videos in Companion's own large pictures. It allows about 100
  searches a day.

On Linux it needs Firefox or Chromium. `companion-desktop --check-watch` asks TVmaze and
iPlayer about one well-known programme and says what answers.

**Before this is sold.** The Movie Database must be paid for commercial use, and the
BBC's own terms for reading its pages must be checked.

## Map

**Map** is in the list on the left. The map itself is OpenStreetMap, the free map
that people all over the world keep up to date.

- **Look round.** Drag the map, turn the wheel, or press + and −. With the
  keyboard, the arrows move it, plus and minus come closer and go further away,
  and Enter chooses what is in the middle. The name of that place is read out.
- **Plan.** Choose Drive, Walk, Cycle, Bus or train, or Draw my own, then where
  from and where to. Stops can be added, changed, moved and taken out. A drive, a
  walk or a bicycle ride is worked out along the roads and paths, with how far
  and how long it is, one large step at a time, read aloud or printed.
- **Bus or train.** Times change every day, so they are looked up on Google Maps,
  Traveline or National Rail in Internet. Google is told only where the journey
  starts and ends. The times can be written in the note of the journey.
- **Draw my own.** Each press on the map goes on with the line, and its length is
  measured. It suits a walk across fields that no route planner knows.
- **Print.** A journey prints as a large map with the stops lettered, street maps of
  where it starts and ends when it is long, and every step in words. "Print this map"
  prints what the map shows, with the user's own places and notes. The paper is on
  its side at first, and Portrait turns it upright. Easier to read makes the words
  larger and the colours stronger, and Black on white leaves out all colour. The
  makers of the map are named under every one.
- **Saved.** Any place can be kept with a name and a note: home, friends, the
  doctor, or a memory. Whole journeys are kept in the same list.
- **Near.** Toilets, benches, buses, chemists, cafés, parking and history within
  half a mile of the middle of the map.
- **History.** The places and journeys the user has said they went to, by day. The
  computer does not know where it is, so nothing is written down by itself.

It is for planning before leaving. It does not follow the user, and it knows
nothing of traffic or closed roads.

"Directions to the hospital", "plan a walk to the park" and "where is Whitby on
the map" can be said or typed anywhere.

What leaves this computer: which parts of the map are looked at goes to
OpenFreeMap. The places of a journey go to FOSSGIS, who run OpenStreetMap's route
planner. The words of a search go to OpenStreetMap, only when Search is pressed
and only when they are not known here. None of them is told the user's name. Notes
stay on this computer, in `map.json`, which is in the backup and is not locked by
the PIN. Parts of the map already looked at are kept for a month, at most 300 MB,
so they work without the internet.

`companion-desktop --check-map` asks each of the three services one question and says
whether it answers.

**Before this is sold.** The route planner and the search are run by volunteers for
light use: about one question a second for everybody together. OpenFreeMap allows
any use. With many users, the addresses at the top of `crates/feeds/src/maps.rs`
must point to a paid service or one of our own.

## Games

**Games** on Home makes a new puzzle in a moment:

- **Sudoku**, 4 by 4, 6 by 6 or 9 by 9. Every one has a single answer.
- **Crossword** and **Word search**, about the garden, the kitchen, animals,
  Britain, music and more, or made from your own words. Write "Tom, my
  grandson" and Tom is in the crossword.
- **Jumbled words** and **Matching pairs**.

Each can be easy, medium or hard. There is no clock and no score to lose. A
number or letter can be filled in for you, and mistakes are shown only if you
switch that on, with a line through them as well as a colour. Everything works
with the mouse alone or the keys alone, and a game is kept when you leave it.

**Print this** puts the puzzle on paper in large type, through the same
printing window as everything else, with the answers on a page of their own at
the end. Matching pairs is only for the screen.

On Home you can type or say "play sudoku" or "make me a crossword". The puzzles
and clues are made on the computer. Nothing is sent anywhere.

## New versions

A copy of Companion that is installed on Windows takes new versions by itself, once
they are published. Each one is signed, and is tried before the old one is replaced.
If it fails, the old one comes back. [How to send one](docs/updates.md).

## Starting instead of Windows

Companion can open on top of the normal desktop when the computer starts, or in place of
it. Both are a choice in Settings, Starting up. If it fails, or its file is gone, the
normal desktop comes by itself, and Ctrl, Alt and Home together bring it at any time.
[For whoever sets it up](docs/instead-of-windows.md).

## Build on Fedora

    sudo dnf install cargo rust gcc gcc-c++ alsa-lib-devel gtk3-devel webkit2gtk4.1-devel gstreamer1-devel gstreamer1-plugins-base-devel rpm-build
    cargo build -p companion_browser           # SafeSerf
    cargo run -p companion_shell -- --window   # in a window, for testing
    ./packaging/build-rpm.sh                   # makes dist/*.rpm

The package is only built when `COMPANION_CONTACT` holds an email address or a
website where the makers of Companion can be reached. It is sent with every request
for the free forecast, because MET Norway blocks programs that leave it out. Do not
use a personal address: anybody can read it.

    COMPANION_CONTACT="https://..." ./packaging/build-rpm.sh

Needs Rust 1.95 or newer (`rustc --version`). Use rustup if Fedora's is older.

    cargo test --workspace                     # the checks
    SCREENS=screens cargo test -p companion_shell -- --ignored   # a picture of every screen

## If something goes wrong

- Alt+F4 asks to go back to the normal desktop. The Super key still shows GNOME.
- `companion-desktop --stop-starting` stops it opening by itself.
- If it fails four times in two minutes it closes and stops starting by itself.
- **Help**, then **Something is not working**, saves one file with everything needed to
  find the fault: `Companion report <date>.txt`, in Downloads. "Copy it" puts the same on
  the clipboard, and "See what is in it" shows it first.
- If Companion can't open at all it saves that report by itself, and says where. To make
  one by hand, run `companion-desktop --save-report`, or `CompanionDesktop.exe --save-report`
  on Windows.
- The notes it is made from are in `~/.local/share/companion-desktop/logs`, or
  `%LOCALAPPDATA%\CompanionDesktop\logs` on Windows. They never go anywhere by themselves,
  and the oldest are dropped, so they stay below about 1.2 MB.
- The notes hold the screens and pop-ups that were opened, what Companion said when those
  words are part of the program, and the computer's own reasons for a fault. They do not
  hold names, amounts, searches, addresses, passwords or anything from a letter, an email
  or a file. `crates/core/src/log.rs` is where that is made sure of. This repository is
  public, so reports are kept out of it by `.gitignore`.
- If the screen is slow, start it from a terminal with
  `COMPANION_TIMES=times.csv companion-desktop`, use it for a minute, and send the file
  to whoever is helping. It holds only times and the names of screens: when, which
  screen, milliseconds for our part and for the whole picture, and how many pictures of
  web pages there have been.
- To try Companion out on somebody's own Windows computer, set `COMPANION_TEST_FOLDER`
  to an empty folder first, such as `E:\try`. Every letter, picture and record is then
  kept in there, theirs are not looked at, and starting with the computer is refused.

## How it is arranged

| Folder | What it does |
| --- | --- |
| `crates/core` | Requests, money records, file search, letters, settings, saving, fault rules. No screen or system calls. |
| `crates/platform` | The only code that talks to Fedora or Windows. Each function does one named thing; there is no general "run a command". |
| `crates/voice` | The realistic voice, hearing, and their download. |
| `crates/ai` | AI services, keys, sign-in, and the complete list of actions an AI may ask for. |
| `crates/feeds` | The weather forecast, the news headlines, what the map asks for, and the lists of programmes. |
| `crates/map` | Reads and draws pieces of the map. No screen or internet. |
| `crates/picture` | Every change to a picture: light, looks, mending, background, drawing and saving. No screen, internet or system calls. |
| `crates/browser` | SafeSerf's page engine, a separate program. Linux only so far. |
| `crates/shell` | The screens and the controls. |
| `packaging` | The Fedora package. |

The program runs as two processes. One only watches, and makes sure the user
ends at a working desktop if the other, which draws the screen, closes or fails.

On GNOME the screen uses XWayland, because Wayland does not let an app keep the
floating Home button on top.

## Not built yet

See `ROADMAP.md`.

## Windows 11

    rustup target add x86_64-pc-windows-gnu
    cargo build --release --target x86_64-pc-windows-gnu

It compiles without SafeSerf's own engine, so web pages open in the usual browser.
It has not yet been run on a Windows computer.
