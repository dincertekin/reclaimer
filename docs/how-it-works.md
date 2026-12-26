# How Reclaimer recovers files

When you delete a file, the data usually isn't erased. The computer just
forgets where it was and marks the space as free. Until something new is
written there, the file can be brought back. Reclaimer looks in three ways,
depending on what you scan.

- [Drives, SD cards, USB sticks and disk images](#drives-sd-cards-usb-sticks-and-disk-images)
- [Phones](#phones)
- [What can't be recovered](#what-cant-be-recovered)
- [Permissions on each platform](#permissions-on-each-platform)

## Drives, SD cards, USB sticks and disk images

A scan has two stages.

### 1. Ask the file system

Deleting a file rarely erases its record; the file system just marks it as
unused. Reclaimer reads the partition table (MBR, with logical partitions, or
GPT, or none on cards formatted whole), then each volume's records:

| File system | Where it's used | What a deleted file leaves behind |
|-------------|-----------------|-----------------------------------|
| FAT12 / FAT16 / FAT32 | SD cards, USB sticks, cameras | Name (FAT loses the first letter of a short 8.3 name), folder, size, date |
| exFAT | SD cards of 64 GB and more, USB drives | Full name, folder, size, date, and whether the data was in one piece |
| NTFS | Windows disks | Full name, folder, dates, and an exact map of every fragment |

Files come back with their real names, saved into their original folders.
If some of a file's space has since been given to another file, it's marked
**Partial**: it may open with pieces missing. So are NTFS files that were
compressed or encrypted, because their data can't be used as it lies on disk.

### 2. Search every block

Then every block is searched for files the file system has forgotten: on a
reformatted card, or when a folder's own record was overwritten. This is
called *carving*. Each file type starts with fixed bytes (its "magic
number"); finding the start is easy, finding the **end** is what matters.
Reclaimer never guesses. Each format's carver walks the file's own structure
until it ends:

| Format | Starts with | Ends where |
|--------|-------------|------------|
| JPEG | `FF D8 FF` | `FF D9`, reached by hopping segment to segment (skipping EXIF thumbnails) |
| PNG | `89 50 4E 47 0D 0A 1A 0A` | after the `IEND` chunk |
| GIF | `GIF87a` / `GIF89a` | the `3B` trailer, after walking all blocks |
| MP4 · MOV · HEIC · AVIF · 3GP · CR3 | `ftyp` box at offset 4 | after the last top-level box |
| TIFF · CR2 · NEF · ARW · DNG | `II 2A 00` / `MM 00 2A` | after the furthest data that any of its directories points to |
| PDF | `%PDF-` | the last `%%EOF` (or the exact length in linearized PDFs) |
| ZIP · DOCX · XLSX · PPTX | `PK 03 04` | the end-of-central-directory record that points back to this file |
| SQLite | `SQLite format 3` | page size × page count from the header |

Files already found by name aren't reported twice, and space that belongs to
files that still exist is skipped, so the results show only what was lost.
That takes a file system Reclaimer can read. On others (APFS, HFS+, ext4, XFS,
Btrfs, ReFS), or a badly damaged one, files that still exist turn up too, and
the results say so.

Drives are only ever opened **read-only**, and unreadable (bad) sectors are
skipped instead of stopping the scan. A file with bad sectors is saved with
zeros in their place and marked **Partial**. A failing drive can take seconds
to give up on one sector, so after a minute of that Reclaimer skips the rest of
that 4 MB area, and tells you that parts of the drive can't be read. Reclaimer
refuses to save recovered files onto the drive being scanned, because that
could overwrite the very files you want back.

## Phones

Neither iPhones nor modern Android phones let a computer read their raw
storage, so Reclaimer copies everything the phone hands over, its trash
included.

**iPhone on a cable.** Through the system's iPhone connection service
(usbmuxd) and Apple's file service (AFC), Reclaimer copies the whole camera
roll. Photos in **Recently Deleted** are still on the phone until they're
purged, so they come back too; the Photos library database (including its
write-ahead log, where the newest changes are) says which ones they are.

**Android on a cable.** Over USB file transfer (MTP), Reclaimer copies
photos, videos, audio and documents from shared storage: camera, screenshots,
downloads, WhatsApp media. App-private data and thumbnail caches are
skipped. Since Android 11, the gallery's trash keeps files for 30 days as
hidden `.trashed-<time>-<name>` files; Reclaimer brings them back under their
real names, along with Samsung Gallery's `.Trash` folder.

**iPhone backups on this computer.** A Finder or iTunes backup holds the
Camera Roll (Recently Deleted included), Messages attachments and WhatsApp
media. Its files are stored under hashed names; Reclaimer reads the backup's
index (`Manifest.db`) to give each one its real name and folder.

**Encrypted iPhone backups.** These need the password that was set in Finder or
iTunes. Every file has its own key, and the password unlocks those keys, so
there's no way in without it. Apple makes checking a password slow on purpose:
it takes a few seconds. Reclaimer doesn't save the password. The recovered
files it saves aren't encrypted.

**Deleted messages in iPhone backups.** Messages keeps every text and
iMessage in an SQLite database, `sms.db`, and the backup has a copy.
Deleting a message doesn't erase its row straight away. SQLite marks the
space free, and the row stays there until something new is written over it:

| Where a deleted row survives | What's left of it |
|------------------------------|-------------------|
| A free block inside a page | Everything but its first 4 bytes, which held its length and number. Reclaimer finds the row from the record that follows, using the table's shape |
| A page the table no longer uses | The whole row |
| An older copy of a page, in the main file or the write-ahead log | The whole row, as it was before the change |

Reclaimer leaves out every message still in the conversation and lists the
rest, with their date and contact, in `Messages/Deleted Messages.txt`.
Messages in **Recently Deleted** (iOS 16 and later) are included and marked.
The phone rewrites a message when it's delivered or read, so old copies of
messages that still exist are common. Reclaimer recognises them by the
message's unique id and leaves them out.

**Deleted WhatsApp messages in iPhone backups.** WhatsApp's database,
`ChatStorage.sqlite`, is read the same way, into
`WhatsApp/Deleted Messages.txt`. On Android, WhatsApp's database can't be read over a cable and its backups are
encrypted.

Apple's SQLite zeroes some deleted rows as it goes, and new messages reuse
the space, so how many come back varies. Rows recently deleted, before the
phone tidies its database, are the most likely to survive.

## What can't be recovered

- **Photos removed from an iPhone's Recently Deleted.** Every file on an
  iPhone has its own encryption key, and iOS destroys that key when a file is
  deleted for good. No tool can read the data afterwards. An older backup, or
  iCloud within its 30 days, may still have a copy.
- **Files deleted from a phone's internal storage after the trash empties.**
  Modern Android encrypts each file too.
- **Files on SSDs, after a while.** SSDs erase freed space in the background
  (TRIM), often within minutes. SD cards and USB sticks usually don't.
- **The internal SSD of Apple silicon and T2 Macs.** It's always encrypted
  by the hardware, so raw reads return noise. Reclaimer shows it, disabled.
- **Overwritten files.** Once new data lands on a deleted file's space, that
  part is gone. Stop using a card or drive as soon as you notice a loss.

Not yet, but planned: NTFS files so fragmented that their map of pieces
spills into extension records. Reclaimer doesn't list these by name yet.

## Permissions on each platform

| Platform | Drives | Phones |
|----------|--------|--------|
| macOS | The system password prompt appears when you scan a drive | iPhone: tap **Trust**. Backups need **Full Disk Access** (the app offers a shortcut). Android: macOS's camera service is asked to step aside; quit Photos, Image Capture and Android File Transfer if they're open |
| Windows | Windows asks for administrator rights when you scan a drive | iPhone: install **Apple Devices** (or iTunes) from the Microsoft Store. Android: works with Windows' own MTP support |
| Linux | The system password prompt appears when you scan a drive. It needs `pkexec` (polkit), which most desktops have; without it, run Reclaimer with `sudo` | iPhone: install `usbmuxd`. Android: allow USB access with a udev rule: `SUBSYSTEM=="usb", MODE="0666"` in `/etc/udev/rules.d/99-mtp.rules`, then `sudo udevadm control --reload-rules` |

Only opening the drive uses those rights, and only for reading. The rest of
Reclaimer runs as a normal app: on Windows and Linux, a second copy of it opens
the drive, hands it over and exits.

iPhone backups live in `~/Library/Application Support/MobileSync/Backup`
(macOS) and `%APPDATA%\Apple Computer\MobileSync\Backup` or
`%USERPROFILE%\Apple\MobileSync\Backup` (Windows).
