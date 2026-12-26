//! Unlocking encrypted iPhone backups.
//!
//! Every file in one is encrypted with its own key (AES-256-CBC). That key is
//! wrapped (RFC 3394) with one of a few "class" keys, and those sit in the
//! backup's keybag, wrapped with a key made from the backup's password. The
//! keybag is a list of values, each a 4-letter tag, a length and the bytes.
//!
//! The cryptography itself comes from the RustCrypto crates.

use std::collections::HashMap;
use std::io::{self, Read, Write};

use aes::Aes256;
use aes_kw::KekAes256;
use cbc::cipher::{BlockDecryptMut, KeyIvInit, generic_array::GenericArray};
use pbkdf2::pbkdf2_hmac;
use sha1::Sha1;
use sha2::Sha256;

pub type Key = [u8; 32];

const BLOCK: usize = 16;
const CHUNK: usize = 1 << 20;
/// Set when a class key is wrapped with the password. The others are tied to
/// the phone's own hardware.
const WRAPPED_WITH_PASSWORD: u32 = 2;
/// Apple uses 10 million. Far more is a damaged keybag, and would take hours.
const MAX_ROUNDS: u32 = 100_000_000;

/// The class keys of an unlocked backup.
pub struct Keys(HashMap<u32, Key>);

impl Keys {
    /// Takes a few seconds: the password's key is slow to make on purpose.
    pub fn unlock(keybag: &[u8], password: &str) -> io::Result<Self> {
        let keybag = parse(keybag).ok_or_else(|| damaged("its keys can\u{2019}t be read"))?;
        let password_key = keybag
            .password_key(password)
            .ok_or_else(|| damaged("its keys can\u{2019}t be read"))?;
        let keys: HashMap<u32, Key> = keybag
            .classes
            .iter()
            .filter(|class| class.wrap & WRAPPED_WITH_PASSWORD != 0)
            .filter_map(|class| Some((class.number, unwrap(&password_key, &class.wrapped)?)))
            .collect();
        // Unwrapping checks itself, so a wrong password unlocks nothing.
        if keys.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "That password doesn\u{2019}t open this backup.",
            ));
        }
        Ok(Self(keys))
    }

    /// The key for a file or the manifest, stored as its class number
    /// (little-endian) and the wrapped key.
    pub fn file_key(&self, stored: &[u8]) -> Option<Key> {
        let (class, wrapped) = stored.split_first_chunk::<4>()?;
        unwrap(self.0.get(&u32::from_le_bytes(*class))?, wrapped)
    }
}

fn damaged(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("This backup is damaged: {what}."),
    )
}

fn unwrap(key: &Key, wrapped: &[u8]) -> Option<Key> {
    let mut out = [0; 32];
    KekAes256::from(*key).unwrap(wrapped, &mut out).ok()?;
    Some(out)
}

#[derive(Default)]
struct Keybag {
    salt: Vec<u8>,
    rounds: u32,
    /// A first, much slower round of key making, since iOS 10.2.
    first_salt: Vec<u8>,
    first_rounds: u32,
    classes: Vec<Class>,
}

#[derive(Default)]
struct Class {
    number: u32,
    wrap: u32,
    wrapped: Vec<u8>,
}

impl Keybag {
    fn password_key(&self, password: &str) -> Option<Key> {
        if self.rounds == 0 || self.rounds > MAX_ROUNDS || self.first_rounds > MAX_ROUNDS {
            return None;
        }
        let mut secret = password.as_bytes().to_vec();
        if self.first_rounds > 0 {
            let mut first = Key::default();
            pbkdf2_hmac::<Sha256>(&secret, &self.first_salt, self.first_rounds, &mut first);
            secret = first.to_vec();
        }
        let mut key = Key::default();
        pbkdf2_hmac::<Sha1>(&secret, &self.salt, self.rounds, &mut key);
        Some(key)
    }
}

fn parse(mut bytes: &[u8]) -> Option<Keybag> {
    let mut keybag = Keybag::default();
    let mut uuids = 0;
    while !bytes.is_empty() {
        let (tag, rest) = bytes.split_first_chunk::<4>()?;
        let (len, rest) = rest.split_first_chunk::<4>()?;
        let (value, rest) = rest.split_at_checked(u32::from_be_bytes(*len) as usize)?;
        bytes = rest;

        let number = || Some(u32::from_be_bytes(value.try_into().ok()?));
        if tag == b"UUID" {
            // The first is the keybag's own; each one after starts a class.
            uuids += 1;
            if uuids > 1 {
                keybag.classes.push(Class::default());
            }
            continue;
        }
        match (tag, keybag.classes.last_mut()) {
            (b"SALT", None) => keybag.salt = value.to_vec(),
            (b"ITER", None) => keybag.rounds = number()?,
            (b"DPSL", None) => keybag.first_salt = value.to_vec(),
            (b"DPIC", None) => keybag.first_rounds = number()?,
            (b"CLAS", Some(class)) => class.number = number()?,
            (b"WRAP", Some(class)) => class.wrap = number()?,
            (b"WPKY", Some(class)) => class.wrapped = value.to_vec(),
            _ => {}
        }
    }
    Some(keybag)
}

/// Decrypts `from` into `to`. Encrypted files are padded to whole blocks, so
/// the result is cut to `size`. Returns how much was written, which is less
/// than `size` when the stored file is cut short.
pub fn decrypt(key: &Key, from: &mut dyn Read, to: &mut dyn Write, size: u64) -> io::Result<u64> {
    // Apple starts every file with an all-zero vector: no two share a key.
    let mut cipher = cbc::Decryptor::<Aes256>::new(key.into(), &[0; BLOCK].into());
    let mut buf = Vec::with_capacity(CHUNK);
    let mut written = 0;
    while written < size {
        buf.clear();
        from.take(CHUNK as u64).read_to_end(&mut buf)?;
        let whole = buf.len() - buf.len() % BLOCK;
        if whole == 0 {
            break;
        }
        for block in buf[..whole].as_chunks_mut::<BLOCK>().0 {
            cipher.decrypt_block_mut(GenericArray::from_mut_slice(block));
        }
        let len = (whole as u64).min(size - written);
        to.write_all(&buf[..len as usize])?;
        written += len;
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(tag: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
        [tag, &(bytes.len() as u32).to_be_bytes()[..], bytes].concat()
    }

    /// The example in RFC 3394, section 4.6.
    #[test]
    fn unwraps_the_published_example() {
        let key: Key = std::array::from_fn(|i| i as u8);
        let wrapped = [
            0x28, 0xC9, 0xF4, 0x04, 0xC4, 0xB8, 0x10, 0xF4, 0xCB, 0xCC, 0xB3, 0x5C, 0xFB, 0x87,
            0xF8, 0x26, 0x3F, 0x57, 0x86, 0xE2, 0xD8, 0x0E, 0xD3, 0x26, 0xCB, 0xC7, 0xF0, 0xE7,
            0x1A, 0x99, 0xF4, 0x3B, 0xFB, 0x98, 0x8B, 0x9B, 0x7A, 0x02, 0xDD, 0x21,
        ];
        let expected: Vec<u8> = (0..8)
            .map(|i| i * 0x11)
            .chain((8..16).map(|i| i * 0x11))
            .chain(0..16)
            .collect();
        assert_eq!(unwrap(&key, &wrapped).unwrap().as_slice(), expected);

        let mut changed = wrapped;
        changed[5] ^= 1;
        assert_eq!(unwrap(&key, &changed), None);
        assert_eq!(unwrap(&key, &wrapped[..39]), None);
    }

    #[test]
    fn damaged_keybags_never_panic() {
        let good = [
            value(b"UUID", &[1; 16]),
            value(b"SALT", &[2; 20]),
            value(b"ITER", &2_u32.to_be_bytes()),
            value(b"UUID", &[3; 16]),
            value(b"CLAS", &3_u32.to_be_bytes()),
            value(b"WRAP", &2_u32.to_be_bytes()),
            value(b"WPKY", &[4; 40]),
        ]
        .concat();
        let mut rng = crate::fuzz::Rng::new(0x0FF1_CE00_5A17_0001);
        for _ in 0..crate::fuzz::rounds(200) {
            let mut bytes = good.clone();
            rng.damage(&mut bytes, good.len());
            // Only the parser: a damaged round count could take minutes.
            let _ = parse(&bytes);
        }
    }

    #[test]
    fn damaged_keybags_are_errors() {
        let uuid = value(b"UUID", &[1; 16]);
        let rounds = |n: u32| value(b"ITER", &n.to_be_bytes());
        for keybag in [
            Vec::new(),
            b"SALT\xFF\xFF\xFF\xFF".to_vec(),
            [uuid.clone(), rounds(0)].concat(),
            [uuid.clone(), rounds(u32::MAX)].concat(),
            [uuid.clone(), value(b"ITER", &[1])].concat(),
            [uuid.clone(), rounds(1), uuid, value(b"WPKY", &[0; 7])].concat(),
        ] {
            assert!(Keys::unlock(&keybag, "test").is_err());
        }
    }
}
