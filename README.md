<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-dark.svg">
    <img src=".github/assets/logo.svg" alt="Reclaimer logo" width="160">
  </picture>
  <h1>Reclaimer</h1>
  <p>Get your deleted photos, videos and files back.</p>
</div>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-111827" alt="MIT license"></a>
  <img src="https://img.shields.io/badge/macOS%20·%20Windows%20·%20Linux-111827" alt="macOS, Windows and Linux">
  <img src="https://img.shields.io/badge/built%20with-Rust-111827?logo=rust" alt="Built with Rust">
</p>

<p align="center">
  <a href="#download">Download</a> ·
  <a href="#what-can-it-recover">What it recovers</a> ·
  <a href="#questions">Questions</a> ·
  <a href="docs/how-it-works.md">How it works</a>
</p>

---

Reclaimer recovers deleted files from drives, SD cards, USB sticks and phones.
It's free, open source, and works on Mac, Windows and Linux.

Choose a drive, card or phone, press **Scan**, and your files come back,
with their real names and folders whenever the drive still remembers them.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshot-choose-dark.png">
  <img alt="Reclaimer's first screen: an SD card selected and ready to scan, with two phones and a disk image as other choices" src=".github/assets/screenshot-choose.png">
</picture>

- **Simple.** One screen to choose, one button to scan.
- **Safe.** It only reads your drive, never changes it. Nothing leaves your computer.
- **Honest.** Every file is marked **Intact** or **Partial**, so you know what you're getting.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshot-results-dark.png">
  <img alt="Reclaimer after a scan: a map of the drive showing where files were found, the recovered photos and other files in a list below, and the selected photo's details on the right" src=".github/assets/screenshot-results.png">
</picture>

> [!IMPORTANT]
> **Just lost something?** Stop using that card, drive or phone until you've
> recovered it. New files can be written over the deleted ones.

## Download

| Your computer | Download |
|---|---|
| **Mac** | [Reclaimer-macOS.zip](https://github.com/dincertekin/reclaimer/releases/latest/download/Reclaimer-macOS.zip), then drag it to Applications |
| **Windows** | [Reclaimer-Windows.exe](https://github.com/dincertekin/reclaimer/releases/latest/download/Reclaimer-Windows.exe) |
| **Linux** | [Reclaimer-Linux-x86_64.tar.gz](https://github.com/dincertekin/reclaimer/releases/latest/download/Reclaimer-Linux-x86_64.tar.gz), then run `./install.sh` |

The apps aren't signed yet, so the first time you open one:

- **Mac:** open it once and close the warning, then go to **System Settings →
  Privacy & Security** and click **Open Anyway**.
- **Windows:** click **More info**, then **Run anyway**.

## What can it recover?

| From | What comes back |
|---|---|
| **SD cards and USB sticks** | Deleted photos (camera RAW too), videos and documents, even after a quick format |
| **Hard drives** | Deleted files, often with their names and folders |
| **iPhone** (on a cable) | Your photos, including **Recently Deleted** |
| **Android** (on a cable) | Photos, videos and documents, including the gallery's **trash** |
| **iPhone backups**, encrypted ones too | Photos, WhatsApp media, and **deleted text and WhatsApp messages** |
| **Disk images** | Any `.img`, `.dd`, `.iso` or `.dmg`: drop it onto the window |

Some things can't come back, with any app: photos removed from an iPhone's
Recently Deleted album, and files deleted from most SSDs. The questions below
explain why.

## Questions

<details>
<summary><b>Can it recover photos I deleted from my iPhone's Recently Deleted album?</b></summary>
<br>
No, and no other app can either. An iPhone encrypts every file and destroys
the key when a file is deleted for good. Reclaimer can get back everything
still in Recently Deleted (up to 30 days), and read older iPhone backups,
which may still have the photo.
</details>

<details>
<summary><b>Can it recover files from a formatted SD card or USB stick?</b></summary>
<br>
Often, yes. A quick format only clears the list of files; the photos
themselves usually stay until something is written over them.
</details>

<details>
<summary><b>Why can't it find files I deleted from my computer's SSD?</b></summary>
<br>
SSDs erase deleted files in the background (this is called TRIM), often
within minutes. SD cards, USB sticks and hard drives usually don't, so
recovery works much better there.
</details>

<details>
<summary><b>Will scanning damage my drive, or upload my files?</b></summary>
<br>
No. Reclaimer only reads drives, and won't save recovered files onto the
drive you're scanning. It works offline, with no account and no tracking.
</details>

<details>
<summary><b>My phone or drive doesn't show up. What now?</b></summary>
<br>
Use a data cable (some only charge), unlock the phone, then tap
<b>Trust</b> on an iPhone or choose <b>File Transfer</b> on Android. If it
still doesn't appear, run <code>Reclaimer --diagnose</code> and
<a href="https://github.com/dincertekin/reclaimer/issues">open an issue</a>
with what it prints.
</details>

<details>
<summary><b>How is it different from Recuva, PhotoRec or Disk Drill?</b></summary>
<br>
It's free and open source, runs on Mac, Windows and Linux, finds files both
by name and by searching every block, and also reads phones.
</details>

## Support Reclaimer

Reclaimer is free and stays free. If it got your files back, you can
[buy me a coffee](https://buymeacoffee.com/dincertekin), give it a ⭐ on
GitHub, or tell a friend who just lost their photos. Thank you!

## For developers

Install [Rust](https://rustup.rs), clone this repository and run `cargo run`.
[Developing Reclaimer](docs/development.md) covers the project structure and
tests, and [How it works](docs/how-it-works.md) explains the recovery: file
systems, carving and phones. Contributions are welcome: start with
[CONTRIBUTING.md](CONTRIBUTING.md). Please report security issues
[privately](SECURITY.md).

**Coming next:** signed apps.

## License

[MIT](LICENSE) © Dinçer Tekin. Reclaimer is for recovering your own files and
for legitimate forensic work.
