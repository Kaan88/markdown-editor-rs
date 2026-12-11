# Library sync: a plan

**Not built (D-319, 2026-12-11).** The owner: a library folder pointed at a folder another program syncs does the same. Kept as a record.

Written 2026-12-11 for the owner's look, the one stop in `docs/work-plan-2026-12.md` (phase 3,
item 5, lines 118 to 133). Nothing here is built. D-306 allows it: one WebDAV server the owner
names, off by default, off the launch path, the password in the credential store.

Read sections 1, 4 and 9 first: the answer, the drawings, the questions. The rest is how.

**What I read, and what I did not run.** mdedit at `e4399be`; the toolkit at `origin/main`
(`a86a6d11`; mdedit still pins `7613c96`, and phase 1 moves the pin); mdview at `d3be860`. No
code was built or run and no server was asked anything. What I say about servers (Nextcloud,
Synology, rclone) is from memory, not from a run. `ureq` 3.5.2's source is not in this PC's
cargo folder, so that it sends `PROPFIND` and `MKCOL` is to be confirmed in the build's first hour.

## 1. The short answer

- **A synced folder already works, with no code.** Settings › Notes library › Library folder
  takes any folder, and its help line says "Such as a OneDrive folder."
  (`bins/mdedit/src/app/modal.rs:374-382`, `app/library.rs:18-30`). Notes inside the library
  are linked by relative paths for exactly this (`docs/ai-library-plan.md:493-495`). mdview
  follows the same setting (mdview `bins/mdv-app/src/notes.rs:4-9`, `:98-100`).
- **"WebDAV is good enough" holds.** It is the only backend that needs no new crate, no signing
  code and no SSH, and it is what Nextcloud, a Synology and Fastmail already speak. Nothing else
  on the list is as simple except the synced folder above.
- **What WebDAV adds over the synced folder**: no other program has to run; a "Sync now" you
  press and a report you read; conflicts kept as two files the app shows you; the same on
  Windows, Linux and macOS.
- **Cost**: about 9.5 days (the work plan guessed 6 to 8), 10.5 with mdview's button. No new
  package in `Cargo.lock`. Nothing on the launch path, no timer, no thread in the editor.
- **The one rule everything else follows**: sync copies whole files. It never edits or merges
  one. It replaces or removes a file only when that file is byte for byte what the last sync
  left; in every other case both copies are kept.

## 2. The backends compared

"Packages" is what `Cargo.lock` gains (455 today). The owner's allowance is about 5 packages and
200 KB with nothing on the launch path (`docs/work-plan-2026-12.md:21-23`).

| Backend | Who has one | Code | Crates and cost | Risks | Verdict |
|---|---|---|---|---|---|
| **WebDAV** | Nextcloud, ownCloud, Synology and QNAP, Fastmail, Koofr, pCloud, mailbox.org, Hetzner Storage Box, Apache or nginx, `rclone serve webdav` (which puts S3, B2, Drive or SFTP behind WebDAV) | About 1,300 lines of client, 1,500 of sync logic | **0 packages.** `ureq`, `keyring`, `sha2` and `serde_json` are in the engine (`bins/mdedit-ai/Cargo.toml:13-36`); `roxmltree` is in the lock through the fonts | Servers differ (ETag shapes, `If-Match` ignored by some); a plain password, so HTTPS only; no step is atomic across files | **Build this** |
| **A synced folder** (Syncthing, Nextcloud desktop, OneDrive, Dropbox) | Anyone with one of them on each PC | **0 lines: works today** | None | Their program must run; their conflict files have their names and are not shown in the Notes pane; AI run records travel too, and a record from another PC cannot be undone (toolkit `docs/features/i14-signed-run-records.md:17`) | **Say so on the Settings page** |
| S3-compatible (MinIO, Backblaze B2, Cloudflare R2) | Developers with a bucket; it costs money | About 1,200 lines of client; the same sync logic | 0 packages (`hmac`, `sha2` in the lock) but about 300 lines of SigV4 request signing, written by hand and wrong in subtle ways when wrong | Five fields, not three (endpoint, region, bucket, two keys); signing fails when the PC clock is off; no folders, no rename; "write only if unchanged" differs per provider | No. `rclone serve webdav` covers it |
| SFTP | Any Linux box, a NAS | About 900 lines over a library | An SSH stack: `ssh2` (C code, libssh2 and OpenSSL built on four systems) or `russh` (about 100 packages, 2 to 3 MB) | Host keys to show and remember, key files, agents; no ETag, so only time and size to compare | No. Far over the allowance |
| git | The owner; no ordinary user | About 400 lines running the `git` program | None, but `git` must be installed | It merges text and leaves conflict marks inside notes; pictures stay in history for ever; sign-in is git's | No as the app's sync. Fine by hand |
| FTP or FTPS | Old hosting | About 800 lines | A TLS-capable FTP client, new | No ETag, unreliable times; the owner set FTP aside (`docs/PLAN.md:32-33`) | No |
| Dropbox, Google Drive, OneDrive APIs | Everyone | Large | OAuth, an app registered with each company, tokens | Their rules, their changes | No. Their desktop programs are row 2 |
| **A plain folder as the "server"** (a NAS share, a USB stick) | The owner, at once | About 150 lines: the sync logic needs a folder backend for its tests anyway | None | None new | Not in the first build; half a day if asked |

## 3. The design

### 3.1 What syncs, and what never does

The library folder is one folder (`library` beside `settings.ini`, or the one chosen). Directly
in it, each `.md` file is a group's list of links (toolkit `crates/mdshared-app/src/library.rs:1-4`,
`:149-165`). Below it are the groups' folders with notes and pictures, and `.runs` with the AI
run records (`docs/ai-library-plan.md:371-375`).

**Syncs:** every file under the library folder: the lists, the notes, the pictures, anything
else you put there. The server holds the same files under the same names, as plain files you
can read from Nextcloud's web page or a phone.

**Never syncs:**

- A note **outside the library folder**. A list may link `D:/misc/taxes.md` (toolkit
  `library.rs:14-15`); the link travels, the file does not, and the other PC lists it as
  missing, as it does today for a moved file (`:22-23`). The report counts these.
- `settings.ini`, the session, snippets, saved prompts, the prompt history, crash copies, caches,
  AI keys, the sync password. They are beside the settings file, not in the library.
- **`.runs`, the AI run records.** On the toolkit's `main` a record is signed with a key of one
  account on one PC, so another PC cannot undo it anyway (`i14-signed-run-records.md:17`). Undo
  stays on the PC that ran the task; what it removes there is removed elsewhere by the next
  syncs. (In a OneDrive library the records do travel, `docs/ai-library-plan.md:394`.)
  A run made on another PC cannot be undone here: its record's signature is not this PC's key,
  and undo refuses it whole, whatever its kind (D-310).
- Any name starting with a dot, `*.part` and `*.tmp` files, links to other folders, and a file
  over 50 MiB. Each skipped file is named in the report.

### 3.2 Who makes the requests

The editor does not. A helper process does, as the AI's requests are made
(`docs/DESIGN.md:2290-2294`): the release build ends on any panic, so code that reads a
server's answers must not live in the process that holds unsaved text.

| Where | For | Against |
|---|---|---|
| A thread in the editor, on `mdshared-fetch` | One program | `mdshared-fetch` is GET only, with no credentials and no local-network addresses, on purpose (toolkit `crates/mdshared-fetch/src/lib.rs:3-7`, `:43-52`). It would need uploads, verbs and passwords added in its two `unsafe` files. A panic ends the editor. The credential store's code joins the editor |
| **The helper that exists, run as `mdedit-ai sync`** (recommended) | It has `ureq` and `keyring` already. It is in every package and in the updater (`bins/mdedit/src/updater.rs:14-19`, `:27`; `.github/workflows/release.yml:135`, `:175`, `:182`, `:272`). Nothing to package | Its name says AI. Task Manager shows `mdedit-ai` during a sync even with the AI off |
| A new program, `mdedit-sync` | A clean name | About 12 packaging files, the installer, and the Windows update manifest: it needed a new format when `mdedit-ai` was added (`updater.rs:17-19`), and whether 1.7.1's updater takes a third program is not checked. About 1.5 days and a release risk |

A sync is its own short-lived process, not the AI engine the window keeps for a session: no AI
code runs in it and no AI key is read. It speaks JSON lines with the editor as the engine does
(`bins/mdedit-ai/src/proto.rs:1-7`): the editor sends the server, the user name, the folder and
the files with unsaved text; the helper sends progress and the report. It can outlive the
window, so a sync at close never holds the window open.

### 3.3 When it runs

- **Sync now**: the button in the Notes pane's head, the palette ("Sync the library now") and
  the Settings page.
- **When the app opens**: two seconds after the first frame, from the event loop's next idle
  pass, the process started on a job thread (`mdshared_app::job`, toolkit
  `docs/CATALOGUE.md:460`). Nothing is read or started before the first frame.
- **When the app closes**: after the session is saved. The window closes at once; the helper
  finishes alone and leaves its result in a small file. The next run reads it when the Notes
  pane is first shown, as it reads the library itself (`app/library.rs:82-85`), not at launch.
- **When you come back to the window**, at most once in 15 minutes (question 4). The owner's
  mdedit is usually left open, so "open and close" alone would rarely run. This is the focus
  event the window already handles (`bins/mdedit/src/app.rs:3401-3408`), not a timer.
- **Never on a timer.** Idle CPU stays zero (`docs/PLAN.md:57`).
- A sync that starts by itself never asks anything and never shows a dialog. It does what is
  safe, leaves the rest, and puts a dot on the Sync button.

### 3.4 How it compares

For each file there are three facts: the file here, the file there, and what the last sync
recorded for both (the record, 3.9).

- **Changed here?** Its size or time differs from the record; then its SHA-256 is taken to make
  sure. A file only touched, with the same bytes, is not a change.
- **Changed there?** Its ETag differs from the record (size and date where a server gives no
  ETag). One `PROPFIND` per folder lists them.
- **No clock is compared between machines.** "Newer wins" is never used. Times are only a cheap
  hint that a local file may have changed.

| Here | There | What sync does |
|---|---|---|
| same | same | nothing |
| changed or new | same or absent | sends it, on the condition that the server's copy is still the recorded one (`If-Match`, or `If-None-Match: *` for a new file) |
| same or absent | changed or new | fetches it to a temporary file, checks its length, checks the local file is still the recorded one, moves the old file to the Recycle Bin, renames the new one in |
| changed | changed | fetches the other copy. Same bytes: nothing to do. Different: **both are kept** (3.5) |
| gone | same | a removal waiting (3.6) |
| same | gone | a removal waiting (3.6) |
| gone | changed | fetches it: a change beats a removal. Reported |
| changed | gone | sends it again: a change beats a removal. Reported, and listed with the conflicts |

A server that ignores `If-Match` (Test connection finds out, 4.2) is asked for the file's ETag
again just before each write instead. A fetched file gets the server's date and a sent one
carries its own (`X-OC-Mtime`, which Nextcloud honours), so "2 d" beside a note (D-307) means
when it was edited, not when it was synced.

### 3.5 A file changed on both sides

Both are kept, never merged. The copy from this PC keeps its name, so an open tab and every
link stay true. The server's copy is written beside it as `name (conflict 2026-12-11).md`
(a taken name gets `… 2)`), made with the toolkit's `files::create_new`, which never replaces a
file. Then the copy is sent, and only then this PC's file is sent over the server's. At no
moment does either text exist in one place only.

- **A note's conflict copy** is not in any list, so the Notes pane does not show it by itself.
  The pane gets a row at the top, "2 sync conflicts · Show", that opens the report. There each
  pair has **Compare** (the existing compare of two files, `docs/DESIGN.md` section 51) and
  **Remove the copy…** (to the Recycle Bin, after one question).
- **A list's conflict copy** (`Personal (conflict 2026-12-11).md`) is a `.md` file directly in
  the library folder, so it is read as a group. That is useful: you see the other PC's list,
  drag what you want across, and delete the group (which removes the list, never a note). Two
  groups both called "Personal" would confuse, so the shared reader gets an opt-in that names
  such a group by its file name.

List conflicts are the likely kind: add a note to the same group on two PCs between two syncs
and that group's list has changed on both. Question 5 asks whether to merge lists instead.

### 3.6 Removals, renames, moves

- **A removal waits one sync.** The first sync that finds a recorded file gone only notes it
  ("1 removal waiting" in the report). The next one, if the file is still gone and the other
  side still holds the recorded bytes, removes it there. So a folder that was briefly not
  there removes nothing.
- **Here, removed means the Recycle Bin**, never a delete; so does replaced (3.4). The `trash`
  crate is in the lock already (`bins/mdedit/Cargo.toml:27-29`). Where there is no bin (a
  network drive), the file is moved to `sync/kept/<date>/` beside the settings file instead.
- **A big removal stops and asks.** If a sync would remove more than 20 files and more than a
  quarter of what the record holds, on either side, it removes nothing and the report asks. A
  sync that started by itself leaves them waiting.
- **An empty or missing library folder is not "everything was deleted".** It is an error, and
  nothing is sent or removed. The same for a server folder that is gone (3.7, the marker).
- **A rename or a move** is seen as a new file and a removal: the new name is sent at once, the
  old one goes a sync later. No rename detection: it saves an upload and adds a way to be wrong.
  Folders are made when a file needs one and never removed.

### 3.7 The first sync, and a second PC

There is no record yet, so nothing can be told to be old. The rule: **a first sync never
removes and never replaces.** Only here: send. Only there: fetch. On both sides: fetch and
compare; the same bytes are recorded, different bytes are kept twice.

- The first sync always shows what it will do and waits for Start (4.4).
- Empty server, full PC: everything goes up. Full server, empty PC: everything comes down. Both
  full (a second PC with its own library): the two are joined. Each PC has its own `notes.md`
  (toolkit `library.rs:46`), so that one file is nearly always kept twice; the card says so.
- The first sync leaves a small file `.mdsync` in the server's folder with a random id. Each
  later sync checks it. A missing or different id means another or an emptied folder: first-sync
  rules again, with the card.
- A lost or damaged record is the same case. The worst outcome is a removed file coming back.

### 3.8 While it runs

- **Two PCs at once.** WebDAV's own locks are not on every server, so none are used. Every
  write is conditional (3.4): the second writer skips that file and compares again next time.
- **Two syncs on one PC** (both apps, or a close and an open): a lock file beside the record.
  The second says "A sync is already running" and stops.
- **mdedit and mdview both open.** mdedit's pane re-reads by its own look
  (`app/library.rs:441-445`) and open tabs reload as for any change on disk
  (`docs/DESIGN.md:603-605`). mdview's Notes face has no watcher (mdview `notes.rs:8-9`): press
  Refresh.
- **A tab with unsaved text.** The editor names those files to the helper, and they are skipped
  both ways: "Bread.md has unsaved text. Save it and sync again." One that becomes unsaved
  during the sync gets the existing banner (`docs/DESIGN.md:750-752`).
- **A file saved during the sync** is checked before and after it is read; one that moved is
  left for the next sync.
- **An AI run or "Move the notes" writing files.** A sync does not start by itself meanwhile.
- **Big files and pictures** are streamed in 64 KiB pieces, never held whole in memory.
- **Limits**: 20,000 files, 50 MiB a file, 240 characters a path, 8 MiB for one folder's
  listing, folders 16 deep. Past a limit the sync says which and does the rest. The pane's own
  limit of 512 groups (`docs/STATE.md:141-142`) is not changed.
- **Offline.** A sync that started by itself fails quietly: a dot on the button and a tooltip.
  A sync you pressed shows a bar with the reason and Try again (4.7).
- **Retries.** A request that fails on the network, or with 429 or a 5xx answer, is tried twice
  more, after 1 and 4 seconds. A wrong password is not retried. A request fails after 15 s
  without a connection or 60 s of silence.
- **Cancel** (the ✕ beside the progress): the helper drops the file in hand, writes the record
  and stops. A dropped download is a temporary file, deleted; a dropped upload is checked by
  the next sync.
- **Killed half-way** (power, shutdown): the record is rewritten every 20 files. What is not in
  it is seen next time as "changed on both sides", is fetched, turns out to be the same bytes
  and is recorded. A stale record costs time, never a file.

### 3.9 The record of the last sync

- **Where**: `sync/state-<16 hex>.txt` beside `settings.ini`, the hex from the library folder,
  the server address and the user. Not inside the library: it describes this PC's files, and a
  library folder that travels must not carry it. Another server or folder gets another record,
  and so first-sync rules.
- **Format**: text. A first line `mdsync 1`, the server, the marker's id and the time; then one
  line per file, tab-separated (size, time, SHA-256, the server's ETag and size, a
  waiting-removal mark, the path last); then the open conflicts; then an end line with the
  count and a checksum. Written to a temporary file and renamed over.
- **Reading it cannot panic and cannot harm.** At most 16 MiB is read; each line is split and
  checked, with no indexing. A wrong count, checksum or line means the whole record is
  distrusted: it is renamed `.bad` and the sync runs by first-sync rules. A record with a
  higher version is left alone and the sync refuses ("written by a newer mdedit"), as with run
  records (`docs/ai-library-plan.md:398-404`).

### 3.10 The password, and the connection

- Typed in a secret field (dots, no Copy, wiped: toolkit `docs/CATALOGUE.md:51`, `:330`), sent
  to the helper once on Save, never written to `settings.ini`: exactly as an API key
  (`docs/DESIGN.md:2311-2312`). It is taken out of every message before one leaves the helper,
  as keys are (`docs/DESIGN.md:2314-2315`).
- Kept by `keyring` under the service "mdedit" (`bins/mdedit-ai/src/keys.rs:1-10`), named from
  a digest of the server address and the user, so it is never sent to another server.
  `MDEDIT_SYNC_PASSWORD` stands in for tests, as `MDEDIT_AI_KEY` does (`keys.rs:5-6`).
- The page says "Use an app password": Nextcloud, Fastmail and Stalwart make one for one
  program, and accounts with two-step sign-in need it.
- **Basic sign-in goes with the first request**, not after a challenge: a server that offers
  only `Bearer` in its `WWW-Authenticate` (a Zotero report against some servers) still takes
  Basic with an app password. Stalwart (mail server with WebDAV files since 0.12, at
  `/dav/file/<account>/`) signs in this way; it is one of the servers tried by hand. (Added by
  the apps session, 2026-12-11.)
- **`https://` always; `http://` only to this computer**, the rule phase 0 gives the AI
  (`docs/work-plan-2026-12.md:38-42`). A NAS on plain `http://` is question 2. Certificates are
  checked by the system; there is no "accept anyway" switch.
- **No redirect is followed.** The message names the address to put in Settings. The password
  is sent to the named host only.
- A name from the server is used only if it is a plain relative path: no `..`, no backslash, no
  control character, no name Windows cannot hold. So a wrong or hostile server cannot write
  outside the library folder. Of two names that differ only in case, the second is skipped and
  reported.

### 3.11 What is shared, and what each app opts into

- **Toolkit, a new crate `mdshared-sync`** (its own crate, so an app that does not sync links
  none of it): the comparison as a pure function, the record, the name rules, a `Transport`
  trait with a folder backend (for tests) and the WebDAV client, the run loop and the JSON
  lines. `ureq`, `keyring`, `roxmltree`, `sha2` and `trash` at the versions mdedit's lock has.
- **Toolkit, `mdshared-app::library`**, both additive: the opt-in that names a conflict list by
  its file name; reading the sync settings from mdedit's `settings.ini` beside `library_dir`
  (`library/put.rs:26`, `:74`).
- **Toolkit UI**: nothing new. The settings form, InfoBar, the toast stack, the spinner and the
  thin progress bar are there (`docs/CATALOGUE.md:77`, `:291-292`, `:311`). The Sync button
  draws `glyph::RELOAD` unless a sync glyph is added.
- **mdedit opts into**: `mdedit-ai sync` (about 100 lines of `main` over the crate); the
  settings rows; the button, the progress row, the cards; the triggers; the unsaved-files list.
- **mdview opts into, later** (question 6): a Sync button in its Notes face that starts
  mdedit's helper. The library is mdedit's (mdview `notes.rs:4`), so where there is a library
  there is mdedit. mdview gets no network code and no new crate, and its own sentence about
  the network does not change.

## 4. Mockups

One drawing serves both themes; the shared form and bars lay themselves out. Every state is a
shot in both themes, made with `--sync-demo <state>`: made-up results and no helper, as
`--ai-demo` (`docs/DESIGN.md:2366`).

### 4.1 Settings › Notes library. Shots `settings-notes-library`, `-dark` (exists; three new rows)

```
┌ Settings ────────────────────────────────────────────────────────────────────┐
│ Appearance     │ Notes library                                               │
│ Editor         │                                                             │
│ Indentation    │ Library folder                                              │
│ Typing         │ ┌─────────────────────────────────────────────┐ [ Choose… ] │
│▌Notes library  │ │ Beside the settings file                    │             │
│ Sync server    │ └─────────────────────────────────────────────┘             │
│ Tabs           │ Such as a OneDrive folder: that syncs it with no setup here.│
│ AI service     │                                                             │
│ AI rewrite     │ Sync with a WebDAV server                           [▓▓ On] │
│ Updates        │ Off: no connection is made. The server is on Sync server.   │
│                │ Sync by itself         [ Never │ Open and close │▓+ Return▓]│
│                │ Last sync                                      [ Sync now ] │
│                │ Today 14:03 · 3 sent, 1 received, 2 kept twice              │
└────────────────┴─────────────────────────────────────────────────────────────┘
```

With the switch off, the two rows under it are dimmed with "Needs the switch above.", as on the
Tabs page (`modal.rs:386`). On, with no server: "Name the server on Sync server first."

### 4.2 Settings › Sync server (a new page). Shots `settings-sync-server`, `-dark`

```
│ Notes library  │ Sync server                                                 │
│▌Sync server    │                                                             │
│ Tabs           │ Server address                                              │
│ AI service     │ ┌─────────────────────────────────────────────────────────┐ │
│ AI rewrite     │ │ https://cloud.example.com/remote.php/dav/files/kaan/not…│ │
│ Updates        │ └─────────────────────────────────────────────────────────┘ │
│                │ The folder on the server that holds the library.            │
│                │ User name                         ┌───────────────────────┐ │
│                │                                   │ kaan                  │ │
│                │                                   └───────────────────────┘ │
│                │ Password                  ┌────────────────┐ [Save][Remove] │
│                │                           │ •••••••••••••• │                │
│                │ Kept in Windows Credential Manager. Use an app password.    │
│                │ Connection                             [ Test connection ]  │
│                │ ✓ Connected. It can write. 212 files there.                 │
```

Test connection asks for the folder, then writes, guards and deletes one small probe file. Its
line is one of:

```
│                │ ✕ The server refused the user name or password.             │
│                │ ✕ There is no such folder on the server.       [ Make it ]  │
│                │ ✕ This address is not https. Only this computer may be http.│
│                │ ✕ The server sent us to another address: put that one above.│
│                │ ✓ Connected, read only: it refused a write.                 │
```

Shots `settings-sync-test-refused`, `-nofolder`, `-http`, `-moved`, `-readonly`.

### 4.3 Sync now, and its progress. Shots `sync-idle`, `sync-progress`, `sync-dot`, each `-dark`

```
┌ NOTES ─────────────── ⟳  +  ⋯ ┐   ┌ NOTES ─────────────── ◌  +  ⋯ ┐   ┌ NOTES ────────── ⟳• + ⋯ ┐
│ ▾ Personal                    │   │ ▾ Personal                    │   │ ⚠ 2 sync conflicts Show │
│     Taxes 2026           2 d  │   │     Taxes 2026           2 d  │   │ ▾ Personal              │
│     Receipts             3 h  │   │     Receipts             3 h  │   │     Taxes 2026     2 d  │
│ ▸ Japan 2025                  │   │───────────────────────────────│   │ ▸ Japan 2025            │
│                               │   │ Sending 12 of 40 · Asakusa… ✕ │   │                         │
│                               │   │ ▓▓▓▓▓▓▓▓░░░░░░░░░░░░░░░░░░░░░ │   │                         │
└───────────────────────────────┘   └───────────────────────────────┘   └─────────────────────────┘
   idle: the tooltip says            running: a spinner for the          the dot: the last sync
   "Sync now · last today 14:03"     button, a foot row, ✕ cancels       failed or kept two copies
```

Only ⟳ is new in the head; its other buttons stay as they are. It is not drawn while sync is
off. The foot row reads "Looking…", then "Sending 12 of 40 · name" or "Fetching 3 of 5 · name".
The editor stays usable throughout.

### 4.4 The first sync. Shots `sync-first`, `-dark`

```
╭ First sync with cloud.example.com ─────────────────────────────────────╮
│ Nothing has been sent or changed yet.                                  │
│    212 files here will be sent                                         │
│      3 files there will be fetched                                     │
│      5 files are on both sides. Those that differ are kept twice.      │
│      0 files will be removed. A first sync never removes.              │
│      4 notes are outside the library folder and do not sync.    Show   │
│                                                                        │
│                                           [ Cancel ]  [▓  Start  ▓]    │
╰────────────────────────────────────────────────────────────────────────╯
```

The same card, with "Remove them" for "Start", is what a big removal shows (3.6): "This sync
would remove 240 of 300 files from the server. Nothing was removed." Shot `sync-remove-many`.

### 4.5 The result. Shots `sync-toast`, `sync-conflict-bar`, `sync-report`, each `-dark`

A sync with nothing to tell says nothing when it started by itself. One you pressed ends in a
toast:

```
                 ╭──────────────────────────────────────────────╮
                 │ ✓ Synced · 3 sent, 1 received       Details  │
                 ╰──────────────────────────────────────────────╯
```

A sync that kept two copies, however it started, shows a bar until closed:

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ ⚠ Sync kept two copies of 2 files. They were changed on this PC and on       │
│   another.                                              [ Show them ]    ✕   │
└──────────────────────────────────────────────────────────────────────────────┘
```

Details, Show them and the pane's "2 sync conflicts" row all open the report:

```
╭ Sync · today 14:03 · cloud.example.com ──────────────────────────────────────╮
│ 3 sent · 1 received · 1 removed here · 2 kept twice · 1 skipped              │
│ KEPT TWICE · CHANGED ON BOTH SIDES                                           │
│ ⚠ Japan 2025/Tokyo/Asakusa.md               [ Compare ] [ Remove the copy… ] │
│     the other PC's text: Asakusa (conflict 2026-12-11).md                    │
│ ⚠ Personal.md, a list                       [ Compare ] [ Remove the copy… ] │
│     the other PC's list is the group "Personal (conflict 2026-12-11)"        │
│ SKIPPED                                                                      │
│   Recipes/Bread.md          unsaved text in a tab. Save it and sync again.   │
│ SENT                                                                         │
│ ↑ Recipes/Soup.md                                                            │
│ ↑ Recipes.md                                                                 │
│ RECEIVED                                                                     │
│ ↓ Personal/Taxes 2026.md                                                     │
│ REMOVED HERE · IN THE RECYCLE BIN                                            │
│ ✕ Personal/old plan.md                                                       │
│ WAITING · REMOVED THERE AT THE NEXT SYNC IF STILL GONE HERE                  │
│   Japan 2025/draft.md                                                        │
│                                                                  [ Close ]   │
╰──────────────────────────────────────────────────────────────────────────────╯
```

A click on a file row opens it. The list scrolls; the summary line and Close stay.

### 4.6 A conflict as you find it in the library. Shots `notes-conflicts`, `-dark`

```
┌ NOTES ──────────────────── ⟳• +  ⋯ ┐     In the folder Japan 2025\Tokyo:
│ ⚠ 2 sync conflicts            Show │
│ ▾ Japan 2025                       │       Asakusa.md                        ← this PC's text
│     Asakusa and the river     5 m  │       Asakusa (conflict 2026-12-11).md  ← the other PC's
│ ▾ Personal                         │
│     Taxes 2026                2 d  │     In the library folder:
│ ▾ Personal (conflict 2026-12-11)   │
│     Taxes 2026                2 d  │       Personal.md
│     Passport renewal          1 d  │       Personal (conflict 2026-12-11).md
└────────────────────────────────────┘
```

The row at the top stays until each pair is down to one file. Removing a copy, by the report's
button or by hand, clears its line at the next look.

### 4.7 An error. Shots `sync-error`, `sync-error-auth`, each `-dark`

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ ✕ Sync did not finish: cloud.example.com did not answer. 12 of 40 files were │
│   done; nothing is lost.                                   [ Try again ]   ✕ │
└──────────────────────────────────────────────────────────────────────────────┘
┌──────────────────────────────────────────────────────────────────────────────┐
│ ✕ Sync is stopped: the server refused the password. Nothing was changed.     │
│                                                   [ Open Sync server ]     ✕ │
└──────────────────────────────────────────────────────────────────────────────┘
```

A sync that started by itself shows only the dot and its tooltip ("Last sync failed 2 h ago: no
connection"), except a refused password, which always shows its bar: it will not mend itself.

### 4.8 At 520 px. Shots `settings-sync-server-520`, `sync-report-520`, `sync-first-520`

```
┌ Settings ──────────────────────────────────────┐  ╭ Sync · today 14:03 ────────────────────────╮
│ Notes library│ Sync server                     │  │ 3 sent · 1 received · 2 kept twice         │
│▌Sync server  │ Server address                  │  │                                            │
│ Tabs         │ ┌─────────────────────────────┐ │  │ KEPT TWICE                                 │
│ AI service   │ │ https://cloud.example.com/r…│ │  │ ⚠ Japan 2025/Tokyo/Asakusa.md              │
│ AI rewrite   │ └─────────────────────────────┘ │  │     Asakusa (conflict 2026-12-11).md       │
│ Updates      │ User name        ┌────────────┐ │  │               [ Compare ] [ Remove copy… ] │
│              │                  │ kaan       │ │  │ ⚠ Personal.md, a list                      │
│              │ Password   ┌────────┐ [Save][✕] │  │               [ Compare ] [ Remove copy… ] │
│              │            │ •••••• │           │  │ SENT                                       │
│              │ Connection  [ Test connection ] │  │ ↑ Recipes/Soup.md                          │
│              │ ✓ Connected. It can write.      │  │                                 [ Close ]  │
└──────────────┴─────────────────────────────────┘  ╰────────────────────────────────────────────╯
```

At this width the help lines under the address and the password go, Remove is an icon, and each
conflict's buttons move to a row of their own. Every Settings page must fit 520 x 360 with
nothing scrolling (the test `every_page_fits_at_the_default_and_the_minimum_at_every_scale`,
`docs/DESIGN.md:1417-1421`). That is why the server has a page of its own.

**What to look for in the dark shots**: the dot on the Sync button, the dimmed rows under the
switch, the progress bar's track, and the warning ink on the conflicts row.

## 5. Risks, and how the design handles each

| Risk | Handling |
|---|---|
| **A file you changed is overwritten** | A file is replaced only when its SHA-256 is the recorded one, checked again just before the rename. Even then the old file goes to the Recycle Bin. Otherwise both are kept (3.4, 3.5) |
| **A file you changed is deleted** | A removal needs the file to hold the recorded bytes, and waits a sync. A change beats a removal, both ways. Here, removed means the Recycle Bin (3.6) |
| **Everything vanishes on one side** (folder not there, server reset, wrong address) | An empty or missing folder is an error. The server's marker file. The big-removal stop. A new address means a new record, so first-sync rules (3.6, 3.7) |
| **The record is lost, stale or damaged** | No record entry means "unknown", and unknown never removes or replaces. A doubtful record is set aside whole (3.9) |
| **Two PCs write at once** | Conditional writes; the loser skips and compares again next time (3.8) |
| **An upload cut short leaves half a file there** | The size is checked after each send; a failed send is not recorded, so it is sent again. Another PC that fetched the half file keeps its old one in the Recycle Bin, and gets the whole one at its next sync |
| **A server that is wrong or hostile** | Answers are parsed in the helper, with size caps and no panic path; a helper that dies changes nothing in the editor. Names are checked as plain relative paths (3.10) |
| **The password leaks** | HTTPS only, no redirects, credential store, secret field, taken out of messages, never in `settings.ini` or the record (3.10) |
| **Unsaved text meets a download** | Files with unsaved text are skipped both ways (3.8) |
| **The launch gets slower, or the app stops idling** | Nothing before the first frame; the helper is another process; no timer. Measured before and after (7) |
| **List conflicts are common and tiresome** | The return trigger keeps PCs close; a list's copy shows as a group you can drag from. Question 5 offers merging |
| **Servers differ** | Test connection learns whether writes are guarded and whether it can write. Stub tests for each quirk; one real run on the owner's server before release (6) |
| **Names one system cannot hold** (`a:b.md` from Linux, `Note.md` beside `note.md`) | Skipped and named in the report; never renamed silently |
| **macOS spells accented names its own way** | Not handled in the first build, and not tested there. The risk is a note listed twice, not a lost one. Said in the release notes |
| **Notes outside the library do not sync, and the owner expects them to** | The first-sync card and every report count them, with Show. "Move the notes" brings them in (`docs/DESIGN.md` sections 74, 75) |

## 6. Tests

No real server in any test. Two stand-ins, both in the toolkit crate:

- **The folder backend**: the "server" is a scratch folder behind the `Transport` trait. The
  whole comparison table runs against it, fast.
- **A stub WebDAV server**: a small listener on this computer, on a port the system picks, as
  the hand-off tests do (`bins/mdedit/src/app/handoff.rs:1197`). It answers `PROPFIND`, `GET`,
  `PUT`, `DELETE` and `MKCOL` from memory and can be told to misbehave. The helper is pointed
  at it by its address, with `MDEDIT_SYNC_PASSWORD`, as the engine's tests use
  `ANTHROPIC_BASE_URL` and `MDEDIT_AI_KEY` (`bins/mdedit-ai/src/api.rs:25`, `keys.rs:5-6`).
  `http://` to this computer is allowed, so the stub needs no certificate.

**What must have a test, each failing with its fix undone:**

1. Every row of the table in 3.4, both ways; a file with the same bytes and a new time is not
   a change.
2. A conflict keeps both: the copy's name, a taken name, and the copy on the server before the
   original is overwritten (the stub records the order of requests).
3. A removal waits one sync; a change beats a removal, both ways; a missing library folder
   removes nothing; the big-removal stop.
4. A first sync, a sync with no record and a changed marker id never remove or replace.
5. The record: round trip; a cut file, a bad line, a wrong checksum, a higher version, 16 MiB
   of noise. None panics and none removes a file.
6. Every write is conditional; a 412 skips the file; a server that ignores `If-Match` gets the
   check before each write.
7. A file changed between the look and the read is left; a local file changed between the
   fetch and the rename is kept, and the fetch becomes a conflict.
8. Files with unsaved text are skipped both ways.
9. Hostile names (`../x`, `C:\x`, a control character, `CON.md`, case twins) write nothing
   outside the folder. A redirect is not followed. A listing over the cap is refused.
10. Cancel, and a helper killed half-way (the stub closes a connection mid-body): the next sync
    ends with both sides equal and nothing lost. A second sync is refused while one runs.
11. The password is in no event, error or file. `http://` to another host is refused before
    any request.
12. In the editor: nothing of sync is read or started before the first frame; with sync off no
    helper starts; the return trigger fires at most once in 15 minutes; each Settings page
    fits 520 x 360.
13. A property test: random changes on two folders, synced in random order with random
    failures, end with both sides equal and every text ever written still in a file.

**By hand, once, before release**: a real sync against the owner's server (question 2) and
against `rclone serve webdav` on this PC, on a copy of a library in a scratch folder with
scratch settings. Never the owner's library, until the owner turns it on.

**Shots**, light and dark: the twenty-one states named in section 4.

## 7. Phases, days, and what is measured

| Phase | What | Days |
|---|---|---|
| A | Toolkit `mdshared-sync`: the comparison, the record, the name rules, the folder backend, the run loop. Tests 1 to 5, 7, 13 | 2.5 |
| B | The WebDAV client on `ureq`, the stub server, Test connection. Tests 6, 9, 10, 11 | 2 |
| C | `mdedit-ai sync`: the JSON lines, the password, the lock, running after the window has gone | 1 |
| D | mdedit: the settings rows and page, the button and progress, the toast, the bars, the report, the first-sync card, the conflicts row, the three triggers, the unsaved-files list. Tests 8, 12. The shots | 3 |
| E | Measurements, the real run, `docs/DESIGN.md`'s section, STATE, the decisions, the release notes, the network sentence in `docs/PLAN.md:28-31`, the README and `SECURITY.md` | 1 |
| | **mdedit** | **9.5** |
| F | mdview: the Sync button that starts mdedit's helper, Refresh after, shots (question 6) | 1 |

One builder and one read-only review a phase, as the work plan says. A and B are toolkit pull
requests; the pins move after them. To reach 8 days: drop the return trigger (0.5), list only
conflicts in the report (0.5), leave "Remove the copy…" out (0.5). I would not.

**Measured before and after, on Windows, release builds, two builds in turn the same day**
(`docs/PLAN.md:74-77`):

- First frame, 15 runs each: before; after with sync off; after with sync on and "open" ticked.
  All three within the day's noise, or it is not merged.
- Idle CPU with sync on, window in front and behind, 60 s each: zero. The editor's private
  memory, idle, sync on: unchanged. A keystroke and a scroll frame during a sync: unchanged.
- The helper: peak memory during a 500-file first sync with a 40 MiB picture (aim: under
  20 MiB), and the time of a sync with nothing to do, against the stub.
- Sizes, reported and not a gate: `mdedit.exe`, `mdedit-ai.exe` (2,265,088 bytes at 1.4.0,
  `docs/release-log.md:215`), and the package count of `Cargo.lock` (455; expected the same).

Not measured, and said so in the report: anything on Linux or macOS.

## 8. Decisions to record when this is approved

Each becomes an entry after D-308, naming D-306: the whole-file rule and "no clock is compared"
(1, 3.4); removals wait, go to the Recycle Bin, and never happen on a first sync (3.6, 3.7);
the record per PC beside the settings, `.runs` and outside notes not synced (3.1, 3.9);
`mdedit-ai sync` makes the requests (3.2); `https://`, or `http://` to this PC or the home network (the owner's answer 2), and no redirects (3.10). And what is
not built: a timer, merging, rename detection, WebDAV locks, S3, SFTP, encryption on the
server, a second server, syncing settings or prompts.

## 9. Questions for the owner

1. **A synced folder already works with no code (section 1). Is built-in WebDAV still
   wanted?** My answer: yes. It needs no other program, it has a button and a report, and it
   treats conflicts where you can see them. The Settings page keeps saying the folder way
   exists.
2. **Which server will you point it at?** The real run before release is made against that
   one. My answer if you have no preference: Nextcloud, and `rclone serve webdav` on this PC.
   If yours is a NAS on plain `http://` in the house, say so: I would then allow `http://` to
   home-network addresses too, with a warning line under the address, and never to the
   internet.
3. **Which program makes the requests?** My answer: `mdedit-ai sync`, the helper every package
   already has. A program of its own, `mdedit-sync`, is cleaner to look at in Task Manager and
   costs 1.5 days and a change to the Windows update manifest.
4. **When does it sync by itself?** My answer: when the app opens, when it closes, and when
   you come back to the window after 15 minutes or more away. No timer. Your mdedit is usually
   left open, so without the third one a sync would rarely happen.
5. **A list changed on both PCs: keep both, or merge them?** My answer: keep both in this
   build. The other PC's list shows as a second group and you drag what you want across. It is
   the rule the whole design rests on: sync never edits a file. If it turns out to happen
   weekly, merging lists line by line is a later change of about 2 days.
6. **Does mdview get a Sync button?** My answer: yes, after mdedit's works: one button that
   starts mdedit's helper, 1 day, no network code in mdview. Until then mdview shows whatever
   mdedit synced, after Refresh.

### The owner's answers (2026-12-11)

1. Yes, build WebDAV.
2. Stalwart over `https://` (its `/dav/file/<account>/`), **and** a NAS on plain `http://` at
   home. `http://` is allowed to a private address (192.168.x, 10.x, 172.16–31.x, fd00::/8)
   or this PC, and to a name ending in `.local`, `.lan` or `.home`, with a warning line under
   the address that the password travels unencrypted on the home network. A name that resolves
   to a public address is still refused (the apps session's reading: "home" is never the
   internet). The AI's rule (phase 0) stays `https://` or this PC only. The real run before
   release is made against Stalwart and a home `http://` server.
3. `mdedit-ai sync`.
4. On open, on close, and on coming back after 15 minutes or more. No timer.
5. Keep both lists.
6. Yes, mdview's button after mdedit's works.
