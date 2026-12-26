# Builds testdata/iphone-backups/ — two fake iPhone backups laid out exactly
# like Finder/iTunes makes them:
#   00008110-000A1B2C3D4E5F6A/   an ordinary backup:
#       Camera Roll: IMG_0001.JPG, and IMG_0002.JPG which Photos.sqlite marks
#                    as in Recently Deleted
#       Messages:    Menu.pdf (an attachment)
#       WhatsApp:    one image
#       sms.db:      messages, three deleted and one in Recently Deleted
#       ChatStorage.sqlite: WhatsApp messages, four deleted (one with its chat)
#       plus a settings file that is not a photo or attachment
#   00008110-000F00DFEEDBEEF01/  an encrypted backup; its password is "test".
#       The encryption is done by Python's hashlib and the openssl command.
#   python3 testdata/make-iphone-backup.py
import datetime, hashlib, os, plistlib, shutil, sqlite3, struct, subprocess

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.join(HERE, "iphone-backups")
shutil.rmtree(ROOT, ignore_errors=True)

image = open(os.path.join(HERE, "photos.img"), "rb").read()
photo1, photo2 = image[1024:1024 + 94978], image[102400:102400 + 42355]
pdf = b"%PDF-1.4\n1 0 obj <<>> endobj\ntrailer <<>>\n%%EOF\n"
modified = 1793990100  # 6 Nov 2026 18:35 UTC

def info(udid, encrypted, manifest={}):
    d = os.path.join(ROOT, udid)
    os.makedirs(d)
    plistlib.dump({
        "Device Name": "Test iPhone",
        "Display Name": "Test iPhone",
        "Product Name": "iPhone 15",
        "Product Type": "iPhone15,4",
        "Unique Identifier": udid,
        "Last Backup Date": datetime.datetime(2026, 11, 3, 20, 15, tzinfo=datetime.timezone.utc),
    }, open(os.path.join(d, "Info.plist"), "wb"))
    plistlib.dump({"IsEncrypted": encrypted, "Version": "10.0", **manifest}, open(os.path.join(d, "Manifest.plist"), "wb"))
    return d

def file_blob(path, size, key=None):
    # What iOS stores per file: an NSKeyedArchiver archive of an MBFile.
    # In an encrypted backup the record points to one more object, its key.
    extra = {"EncryptionKey": plistlib.UID(4), "ProtectionClass": key[0]} if key else {}
    objects = [{"NS.data": key, "$class": plistlib.UID(5)},
               {"$classname": "NSMutableData", "$classes": ["NSMutableData", "NSData", "NSObject"]}] if key else []
    return plistlib.dumps({
        "$version": 100000, "$archiver": "NSKeyedArchiver", "$top": {"root": plistlib.UID(1)},
        "$objects": ["$null",
                     {"$class": plistlib.UID(3), "RelativePath": plistlib.UID(2), "Size": size,
                      "LastModified": modified, "Birth": modified, "Mode": 0o100644, **extra},
                     path,
                     {"$classname": "MBFile", "$classes": ["MBFile", "NSObject"]}] + objects,
    }, fmt=plistlib.FMT_BINARY)

# --- the ordinary backup -------------------------------------------------
d = info("00008110-000A1B2C3D4E5F6A", False)

photos_db = os.path.join(HERE, "photos.tmp")
if os.path.exists(photos_db):
    os.remove(photos_db)
p = sqlite3.connect(photos_db)
p.execute("CREATE TABLE ZASSET (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, ZTRASHEDSTATE INTEGER, ZDIRECTORY VARCHAR, ZFILENAME VARCHAR)")
p.execute("INSERT INTO ZASSET VALUES (1, 3, 0, 'DCIM/100APPLE', 'IMG_0001.JPG')")
p.execute("INSERT INTO ZASSET VALUES (2, 3, 1, 'DCIM/100APPLE', 'IMG_0002.JPG')")
p.commit(); p.close()
photos = open(photos_db, "rb").read()
os.remove(photos_db)

# Messages: a cut-down sms.db with the real column names. Three messages
# deleted for good (one whose text is only in attributedBody, as on newer
# iOS), one in Recently Deleted, and two still in the conversation.
# secure_delete is off so the deleted rows stay in free space.
sms_db = os.path.join(HERE, "sms.tmp")
if os.path.exists(sms_db):
    os.remove(sms_db)
s = sqlite3.connect(sms_db)
s.execute("PRAGMA secure_delete = OFF")
s.execute("CREATE TABLE handle (ROWID INTEGER PRIMARY KEY AUTOINCREMENT UNIQUE, id TEXT NOT NULL, service TEXT)")
s.execute("CREATE TABLE message (ROWID INTEGER PRIMARY KEY AUTOINCREMENT, guid TEXT UNIQUE NOT NULL, text TEXT, handle_id INTEGER DEFAULT 0, attributedBody BLOB, date INTEGER, is_from_me INTEGER DEFAULT 0, date_read INTEGER DEFAULT 0)")
s.execute("CREATE TABLE chat_recoverable_message_join (chat_id INTEGER, message_id INTEGER, delete_date INTEGER, PRIMARY KEY (chat_id, message_id))")
s.execute("INSERT INTO handle VALUES (1, '+447700900123', 'iMessage'), (2, 'friend@example.com', 'iMessage')")
def body(text):
    data = text.encode()
    return (b"\x04\x0bstreamtyped\x81\xe8\x03\x84\x01@\x84\x84\x84\x12NSAttributedString\x00"
            b"\x84\x84\x08NSObject\x00\x85\x92\x84\x84\x84\x08NSString\x01\x94\x84\x01+"
            + bytes([len(data)]) + data + b"\x86\x84\x02iI\x01" + bytes([len(text)]) + b"\x92")
nanos = lambda unix: (unix - 978307200) * 1_000_000_000
messages = [
    (1, "Are we still on for dinner?", 1, None, 1793900000, 0),
    (2, "Yes, 8pm at the usual place", 1, None, 1793900060, 1),
    (3, "The door code is 4512", 1, None, 1793900120, 0),           # deleted
    (4, None, 2, body("Happy birthday! 🎂"), 1793900180, 0),        # deleted, text in attributedBody
    (5, "Running late, sorry", 1, None, 1793900240, 1),             # deleted
    (6, "Call me when you can", 2, None, 1793900300, 0),            # Recently Deleted
]
for rowid, text, handle, attributed, when, me in messages:
    s.execute("INSERT INTO message VALUES (?, ?, ?, ?, ?, ?, ?, 0)", (rowid, f"GUID-{rowid}", text, handle, attributed, nanos(when), me))
s.execute("INSERT INTO chat_recoverable_message_join VALUES (1, 6, ?)", (nanos(1793900400),))
s.commit()
# Reading message 1 rewrites its row, which leaves an old copy in free space.
s.execute("UPDATE message SET date_read = ? WHERE ROWID = 1", (nanos(1793900030),))
s.commit()
for rowid in (3, 4, 5):
    s.execute("DELETE FROM message WHERE ROWID = ?", (rowid,))
    s.commit()
s.close()
sms = open(sms_db, "rb").read()
os.remove(sms_db)

# WhatsApp: a cut-down ChatStorage.sqlite with the real table and column names.
# Rows 1 and 2 still exist; row 2's status changed after it was sent, which
# leaves an old copy of it in free space.
wa_db = os.path.join(HERE, "whatsapp.tmp")
if os.path.exists(wa_db):
    os.remove(wa_db)
w = sqlite3.connect(wa_db)
w.execute("PRAGMA secure_delete = OFF")
w.execute("CREATE TABLE ZWACHATSESSION ( Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, Z_OPT INTEGER, ZSESSIONTYPE INTEGER, ZCONTACTJID VARCHAR, ZPARTNERNAME VARCHAR )")
w.execute("CREATE TABLE ZWAGROUPMEMBER ( Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, Z_OPT INTEGER, ZCHATSESSION INTEGER, ZCONTACTNAME VARCHAR, ZMEMBERJID VARCHAR )")
w.execute("CREATE TABLE ZWAMESSAGE ( Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, Z_OPT INTEGER, ZISFROMME INTEGER, ZMESSAGESTATUS INTEGER, ZMESSAGETYPE INTEGER, ZCHATSESSION INTEGER, ZGROUPMEMBER INTEGER, ZMESSAGEDATE TIMESTAMP, ZFROMJID VARCHAR, ZSTANZAID VARCHAR, ZTEXT VARCHAR, ZTOJID VARCHAR )")
person, stranger, group = "447700900123@s.whatsapp.net", "447700900456@s.whatsapp.net", "120363000000000001@g.us"
w.executemany("INSERT INTO ZWACHATSESSION VALUES (?, 4, 1, ?, ?, ?)",
              [(1, 0, person, "Ayşe"), (2, 1, group, "Hiking club"), (3, 0, stranger, None)])
w.execute("INSERT INTO ZWAGROUPMEMBER VALUES (1, 6, 1, 2, 'Tom', '447700900789@s.whatsapp.net')")
apple = lambda unix: unix - 978307200
for pk, me, chat, member, when, sender, text, to in [
    (1, 0, 1, None, apple(1793901000), person, "Still here, first", None),
    (2, 1, 1, None, apple(1793901060) + 0.25, None, "Still here, second", person),
    (3, 0, 1, None, apple(1793901120) + 0.5, person, "The parcel is with the neighbour", None),  # deleted
    (4, 0, 2, 1, apple(1793901180), group, "Meet at the north gate 🥾", None),                   # deleted
    (5, 1, 1, None, apple(1793901240) + 0.75, None, "Thanks, I'll pick it up", person),          # deleted
    (6, 0, 3, None, apple(1793901300), stranger, "Is the bike still for sale?", None),           # deleted, with its chat
]:
    w.execute("INSERT INTO ZWAMESSAGE VALUES (?, 9, 1, ?, 1, 0, ?, ?, ?, ?, ?, ?, ?)",
              (pk, me, chat, member, when, sender, f"3EB0C0FFEE{pk:04}", text, to))
w.commit()
w.execute("UPDATE ZWAMESSAGE SET ZMESSAGESTATUS = 8, Z_OPT = 300 WHERE Z_PK = 2")
w.commit()
for pk in (3, 4, 5, 6):
    w.execute("DELETE FROM ZWAMESSAGE WHERE Z_PK = ?", (pk,))
    w.commit()
w.execute("DELETE FROM ZWACHATSESSION WHERE Z_PK = 3")
w.commit(); w.close()
whatsapp = open(wa_db, "rb").read()
os.remove(wa_db)

entries = [
    ("CameraRollDomain", "Media/DCIM", 2, None),
    ("CameraRollDomain", "Media/DCIM/100APPLE", 2, None),
    ("CameraRollDomain", "Media/DCIM/100APPLE/IMG_0001.JPG", 1, photo1),
    ("CameraRollDomain", "Media/DCIM/100APPLE/IMG_0002.JPG", 1, photo2),
    ("CameraRollDomain", "Media/PhotoData/Photos.sqlite", 1, photos),
    ("MediaDomain", "Library/SMS/Attachments/3a/10/7C1D-44E2/Menu.pdf", 1, pdf),
    ("AppDomainGroup-group.net.whatsapp.WhatsApp.shared",
     "Message/Media/447700900123@s.whatsapp.net/9/f/9f8e2d1c.jpg", 1, photo2),
    ("AppDomainGroup-group.net.whatsapp.WhatsApp.shared", "ChatStorage.sqlite", 1, whatsapp),
    ("HomeDomain", "Library/Preferences/com.apple.example.plist", 1, b"<plist/>"),
    ("HomeDomain", "Library/SMS/sms.db", 1, sms),
]
def write_files(d, entries, lock=None):
    """Writes the files and Manifest.db. `lock` returns a file's stored key and its encrypted bytes."""
    m = sqlite3.connect(os.path.join(d, "Manifest.db"))
    m.execute("CREATE TABLE Files (fileID TEXT PRIMARY KEY, domain TEXT, relativePath TEXT, flags INTEGER, file BLOB)")
    m.execute("CREATE TABLE Properties (key TEXT PRIMARY KEY, value BLOB)")
    for domain, path, flags, data in entries:
        file_id = hashlib.sha1(f"{domain}-{path}".encode()).hexdigest()
        size, key = len(data) if data else 0, None
        if lock and data is not None:
            key, data = lock(path, data)
        m.execute("INSERT INTO Files VALUES (?, ?, ?, ?, ?)",
                  (file_id, domain, path, flags, file_blob(path, size, key)))
        if data is not None:
            os.makedirs(os.path.join(d, file_id[:2]), exist_ok=True)
            open(os.path.join(d, file_id[:2], file_id), "wb").write(data)
    m.commit(); m.close()

write_files(d, entries)

# --- the encrypted backup -------------------------------------------------
def aes(mode, key, data, *options):
    return subprocess.run(["openssl", "enc", f"-aes-256-{mode}", "-K", key.hex(), *options],
                          input=data, stdout=subprocess.PIPE, check=True).stdout

def encrypt(key, data):
    return aes("cbc", key, data, "-iv", "00" * 16)  # padded to whole blocks

def wrap(kek, key):  # RFC 3394
    a, r = b"\xa6" * 8, [key[i:i + 8] for i in range(0, 32, 8)]
    for t in range(1, 25):
        i = (t - 1) % 4
        b = aes("ecb", kek, a + r[i], "-nopad")
        a, r[i] = (int.from_bytes(b[:8], "big") ^ t).to_bytes(8, "big"), b[8:]
    return a + b"".join(r)

def secret(label, size=32):  # fixed, so the fixture comes out the same each time
    return hashlib.sha256(label.encode()).digest()[:size]

def tag(name, value):
    value = struct.pack(">I", value) if isinstance(value, int) else value
    return name + struct.pack(">I", len(value)) + value

# Real backups use 10,000,000 and 10,000 rounds; that would make tests slow.
first_rounds, rounds = 2000, 1000
first = hashlib.pbkdf2_hmac("sha256", b"test", secret("first salt", 20), first_rounds)
password_key = hashlib.pbkdf2_hmac("sha1", first, secret("salt", 20), rounds, 32)
keybag = (tag(b"VERS", 5) + tag(b"TYPE", 1) + tag(b"UUID", secret("keybag", 16)) + tag(b"HMCK", secret("hmck", 40))
          + tag(b"WRAP", 1) + tag(b"SALT", secret("salt", 20)) + tag(b"ITER", rounds)
          + tag(b"DPWT", 1) + tag(b"DPIC", first_rounds) + tag(b"DPSL", secret("first salt", 20)))
# Class 11 is wrapped with the phone's own key (WRAP 1), not the password.
for number, wrapping in [(1, 2), (3, 2), (4, 2), (11, 1)]:
    kek = password_key if wrapping == 2 else secret("phone")
    keybag += (tag(b"UUID", secret(f"uuid {number}", 16)) + tag(b"CLAS", number) + tag(b"WRAP", wrapping)
               + tag(b"KTYP", 0) + tag(b"WPKY", wrap(kek, secret(f"class {number}"))))

def lock(path, data):
    number = 11 if path.endswith("Locked.jpg") else 4 if path.endswith(".pdf") else 3
    key = secret(path)
    return struct.pack("<I", number) + wrap(secret(f"class {number}"), key), encrypt(key, data)

d = info("00008110-000F00DFEEDBEEF01", True, {
    "BackupKeyBag": keybag,
    "ManifestKey": struct.pack("<I", 4) + wrap(secret("class 4"), secret("manifest")),
})
left_out = ("IMG_0001.JPG", "9f8e2d1c.jpg", "example.plist")  # to keep it small
write_files(d, [e for e in entries if not e[1].endswith(left_out)]
            + [("CameraRollDomain", "Media/DCIM/100APPLE/Locked.jpg", 1, b"locked")], lock)
manifest = os.path.join(d, "Manifest.db")
data = open(manifest, "rb").read()
open(manifest, "wb").write(encrypt(secret("manifest"), data))
print("made", ROOT)
