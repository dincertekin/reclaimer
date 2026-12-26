//! Deleted WhatsApp messages, from its database (`ChatStorage.sqlite`) in an
//! iPhone backup. Their rows are read from the database's free space (see
//! `sqlite::deleted`).
//!
//! WhatsApp rewrites a message's row whenever its status changes (sent,
//! delivered, read), which leaves old copies of messages that still exist.
//! Every message has a unique "stanza" id, which tells those copies apart
//! from deleted messages.
//!
//! On Android, WhatsApp's database can't be read over a cable, and its
//! backups are encrypted.

use std::collections::{HashMap, HashSet};
use std::io;

use crate::fs::Modified;
use crate::phone::messages::{APPLE_EPOCH, Message};
use crate::sqlite::{Database, Value};

/// Message types whose text was written by WhatsApp, not by a person: group
/// changes and system notices.
const NOTICES: [i64; 2] = [6, 10];

/// Every deleted message that can still be read, oldest first.
pub fn deleted_messages(db: Vec<u8>, wal: Option<&[u8]>) -> io::Result<Vec<Message>> {
    let db = Database::open_with_wal(db, wal)?;
    let messages = db.table("ZWAMESSAGE")?;
    let chats = names(&db, "ZWACHATSESSION", "ZPARTNERNAME", "ZCONTACTJID");
    let members = names(&db, "ZWAGROUPMEMBER", "ZCONTACTNAME", "ZMEMBERJID");

    let columns = Columns {
        text: messages.column("ZTEXT"),
        date: messages.column("ZMESSAGEDATE"),
        from_me: messages.column("ZISFROMME"),
        kind: messages.column("ZMESSAGETYPE"),
        chat: messages.column("ZCHATSESSION"),
        member: messages.column("ZGROUPMEMBER"),
        from: messages.column("ZFROMJID"),
        to: messages.column("ZTOJID"),
        id: messages.column("ZSTANZAID"),
    };
    // Messages still in a chat. One "deleted for everyone" keeps its row but
    // loses its text, so an old copy of it is a deleted message.
    let mut known: HashSet<String> = messages
        .rows
        .iter()
        .filter(|row| text(row, columns.text).is_some())
        .filter_map(|row| text(row, columns.id).map(str::to_string))
        .collect();

    let mut found = Vec::new();
    for row in db.deleted_rows("ZWAMESSAGE")? {
        let row = &row.values;
        let Some(body) = text(row, columns.text) else {
            continue;
        };
        if int(row, columns.kind).is_some_and(|kind| NOTICES.contains(&kind)) {
            continue;
        }
        if let Some(id) = text(row, columns.id)
            && !known.insert(id.to_string())
        {
            continue;
        }
        let from_me = int(row, columns.from_me) == Some(1);
        let address = text(row, if from_me { columns.to } else { columns.from });
        found.push(Message {
            sent: value(row, columns.date).and_then(sent),
            from_me,
            contact: int(row, columns.chat)
                .and_then(|chat| chats.get(&chat).cloned())
                .or_else(|| address.map(phone_number)),
            sender: int(row, columns.member).and_then(|member| members.get(&member).cloned()),
            text: body.to_string(),
            recently_deleted: false,
        });
    }
    found.sort_by_key(|message| message.sent.map(|sent| sent.local()));
    Ok(found)
}

struct Columns {
    text: Option<usize>,
    date: Option<usize>,
    from_me: Option<usize>,
    kind: Option<usize>,
    chat: Option<usize>,
    member: Option<usize>,
    from: Option<usize>,
    to: Option<usize>,
    id: Option<usize>,
}

fn value(row: &[Value], column: Option<usize>) -> Option<&Value> {
    row.get(column?)
}

fn int(row: &[Value], column: Option<usize>) -> Option<i64> {
    value(row, column)?.as_int()
}

/// A column's text, if there is any.
fn text(row: &[Value], column: Option<usize>) -> Option<&str> {
    let text = value(row, column)?.as_text()?.trim();
    (!text.is_empty()).then_some(text)
}

/// Row number → the person's or group's name, or else their number. Deleting
/// a chat deletes its row here too, so deleted rows count as well.
fn names(db: &Database, table: &str, name: &str, address: &str) -> HashMap<i64, String> {
    let Ok(rows) = db.table(table) else {
        return HashMap::new();
    };
    let (key, name, address) = (rows.column("Z_PK"), rows.column(name), rows.column(address));
    let deleted = db.deleted_rows(table).unwrap_or_default();
    let mut names = HashMap::new();
    let all = rows
        .rows
        .iter()
        .chain(deleted.iter().map(|row| &row.values));
    for row in all {
        let label = text(row, name)
            .map(str::to_string)
            .or_else(|| text(row, address).map(phone_number));
        if let (Some(key), Some(label)) = (int(row, key), label) {
            names.entry(key).or_insert(label); // rows still there come first
        }
    }
    names
}

/// WhatsApp's address for a person is their number: "447700900123@s.whatsapp.net".
fn phone_number(address: &str) -> String {
    match address.split_once('@') {
        Some((number, "s.whatsapp.net")) => format!("+{number}"),
        _ => address.to_string(),
    }
}

/// Seconds since 2001, often with a fraction.
fn sent(value: &Value) -> Option<Modified> {
    let seconds = match value {
        Value::Int(seconds) => *seconds,
        Value::Real(seconds) => *seconds as i64,
        _ => return None,
    };
    // Up to the year 2100: anything else is damage.
    (1..3_124_224_000)
        .contains(&seconds)
        .then(|| Modified::Utc(seconds + APPLE_EPOCH))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_with_and_without_a_fraction() {
        let expected = Some(Modified::Utc(1_609_459_200)); // 1 Jan 2021
        assert_eq!(sent(&Value::Int(631_152_000)), expected);
        assert_eq!(sent(&Value::Real(631_152_000.75)), expected);
        assert_eq!(sent(&Value::Real(f64::MAX)), None);
        assert_eq!(sent(&Value::Null), None);
    }

    #[test]
    fn damaged_databases_never_panic() {
        let good = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/testdata/iphone-backups/00008110-000A1B2C3D4E5F6A/",
            "7c/7c7fba66680ef796b916b067077cc246adacf01d"
        ))
        .unwrap();
        let mut rng = crate::fuzz::Rng::new(0x3EB0_C0FF_EE00_0001);
        for _ in 0..crate::fuzz::rounds(200) {
            let mut bytes = good.clone();
            rng.damage(&mut bytes, good.len());
            let _ = deleted_messages(bytes, None);
        }
    }

    #[test]
    fn numbers_from_addresses() {
        assert_eq!(phone_number("447700900123@s.whatsapp.net"), "+447700900123");
        assert_eq!(phone_number("12345@g.us"), "12345@g.us");
    }
}
