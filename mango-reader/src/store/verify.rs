//! Signature checks of an extension's file: of its Android package, by the v2 scheme, and of
//! the jar made from it, by the v1 scheme that Android and jarsigner share.
//!
//! A package passes when its signing block holds a valid signature by the pinned certificate
//! over the digest of every byte outside that block.
//!
//! A jar passes when a signer block in META-INF holds a valid signature by
//! the pinned certificate, that signer's .SF file covers MANIFEST.MF, and the
//! manifest covers every other file in the archive.
//!
//! Only SHA-256 with RSA is accepted; anything else is refused rather than guessed at.

use base64::{engine::general_purpose::STANDARD, Engine};
use cms::{
    cert::CertificateChoices,
    content_info::ContentInfo,
    signed_data::{SignedData, SignerInfo},
};
use der::{asn1::ObjectIdentifier, Decode, Encode};
use rsa::{
    pkcs1v15::{Signature, VerifyingKey},
    pkcs8::DecodePublicKey,
    signature::Verifier,
    PublicKey,
};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::{Cursor, Read},
};

const SIGNED_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.2");
const SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1");
const RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");
const SHA256_WITH_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.11");
const MESSAGE_DIGEST: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.4");

const MANIFEST: &str = "META-INF/MANIFEST.MF";
/// Cap on what one archive may unpack to.
const MAX_UNPACKED: u64 = 256 << 20;

#[derive(Debug, PartialEq)]
pub enum VerifyError {
    /// There is no signature to check.
    Unsigned,
    /// Properly signed, but by other keys. Holds their fingerprints.
    WrongKey(Vec<String>),
    /// A broken archive, a broken signature, or content the signature does not cover.
    Invalid(String),
}

type Files = HashMap<String, Vec<u8>>;

/// Checks that `jar` is signed by the certificate with fingerprint `pinned` (sha256, lower-case hex).
pub fn verify_jar(jar: &[u8], pinned: &str) -> Result<(), VerifyError> {
    verify_files(&read_entries(jar)?, pinned)
}

/// Which certificates a file that is installed here was signed by, as fingerprints. It was
/// checked when it came in, so only the signer is looked for.
pub fn signers(file: &[u8]) -> Vec<String> {
    let named = |outcome| match outcome {
        Err(VerifyError::WrongKey(found)) => found,
        _ => Vec::new(),
    };
    let found = named(verify_apk(file, ""));
    if found.is_empty() {
        named(verify_jar(file, ""))
    } else {
        found
    }
}

/// The block of an Android package with its signatures, and what it holds them under.
const SIGNING_BLOCK_MAGIC: &[u8] = b"APK Sig Block 42";
const V2: u32 = 0x7109_871a;
/// RSA with PKCS#1 v1.5 padding and SHA-256, over digests of 1 MB at a time.
const RSA_SHA256_CHUNKED: u32 = 0x0103;

/// Checks that the Android package `apk` is signed by the certificate with fingerprint
/// `pinned`, by APK Signature Scheme v2.
pub fn verify_apk(apk: &[u8], pinned: &str) -> Result<(), VerifyError> {
    declared_entries(apk).ok_or_else(|| invalid("not an archive, or one that two readers could see differently"))?;
    let record = end_record(apk).ok_or_else(|| invalid("the archive has no end"))?;
    let directory = le32(apk, record + 16).ok_or_else(|| invalid("the archive has no list of its files"))? as usize;
    if directory > record {
        return Err(invalid("the archive's list of files is not where it says"));
    }
    // The block lies right before the list of files: its length, pairs of an id and a value,
    // the length again, and its mark.
    let head = &apk[..directory];
    let Some(sizes) = head.strip_suffix(SIGNING_BLOCK_MAGIC) else { return Err(VerifyError::Unsigned) };
    let size = sizes.len().checked_sub(8).and_then(|at| le64(sizes, at)).and_then(|size| usize::try_from(size).ok());
    let broken = || invalid("the signing block is broken");
    let size = size.filter(|size| *size >= 24).ok_or_else(broken)?;
    let start = directory.checked_sub(size).and_then(|at| at.checked_sub(8)).ok_or_else(broken)?;
    if le64(apk, start) != Some(size as u64) {
        return Err(broken());
    }
    let mut pairs = &apk[start + 8..directory - 24];
    let mut block = None;
    while !pairs.is_empty() {
        let length = le64(pairs, 0).and_then(|length| usize::try_from(length).ok()).filter(|length| *length >= 4).ok_or_else(broken)?;
        let pair = pairs.get(8..).and_then(|rest| rest.get(..length)).ok_or_else(broken)?;
        if le32(pair, 0) == Some(V2) && block.replace(&pair[4..]).is_some() {
            return Err(invalid("the signing block has two sets of signatures"));
        }
        pairs = &pairs[8 + length..];
    }
    let mut block = block.ok_or(VerifyError::Unsigned)?;

    let mut signers = part(&mut block).ok_or_else(broken)?;
    let content = content_digest(&apk[..start], &apk[directory..record], &apk[record..], start as u32);
    let mut found = Vec::new();
    while !signers.is_empty() {
        let mut signer = part(&mut signers).ok_or_else(broken)?;
        found.push(apk_signer(&mut signer, &content).map_err(invalid)?);
    }
    match found.iter().any(|fingerprint| fingerprint == pinned) {
        true => Ok(()),
        false if found.is_empty() => Err(VerifyError::Unsigned),
        false => Err(VerifyError::WrongKey(found)),
    }
}

/// Checks one signer's signature and that it is over `content`. Gives the fingerprint of its certificate.
fn apk_signer(signer: &mut &[u8], content: &[u8; 32]) -> Result<String, String> {
    const BROKEN: &str = "a signer is broken";
    let signed = part(signer).ok_or(BROKEN)?;
    let mut signatures = part(signer).ok_or(BROKEN)?;
    let key = part(signer).ok_or(BROKEN)?;

    let mut signature = None;
    while !signatures.is_empty() {
        let mut one = part(&mut signatures).ok_or(BROKEN)?;
        if number(&mut one).ok_or(BROKEN)? == RSA_SHA256_CHUNKED {
            signature = part(&mut one);
        }
    }
    let signature = signature.and_then(|bytes| Signature::try_from(bytes).ok()).ok_or("no signature of a kind Mango checks")?;
    let public = PublicKey::from_public_key_der(key).map_err(|e| format!("unreadable key: {e}"))?;
    VerifyingKey::<Sha256>::new(public).verify(signed, &signature).map_err(|_| "the signature is not by the key it names")?;

    // From here on, what is read was signed.
    let mut rest = signed;
    let mut digests = part(&mut rest).ok_or(BROKEN)?;
    let mut certificates = part(&mut rest).ok_or(BROKEN)?;
    let mut digest = None;
    while !digests.is_empty() {
        let mut one = part(&mut digests).ok_or(BROKEN)?;
        if number(&mut one).ok_or(BROKEN)? == RSA_SHA256_CHUNKED {
            digest = part(&mut one);
        }
    }
    if digest != Some(content.as_slice()) {
        return Err("the file was changed after signing".into());
    }
    let certificate = part(&mut certificates).ok_or(BROKEN)?;
    let read = cms::cert::x509::Certificate::from_der(certificate).map_err(|e| format!("unreadable certificate: {e}"))?;
    let named = read.tbs_certificate.subject_public_key_info.to_der().map_err(|e| e.to_string())?;
    if named != key {
        return Err("the certificate is for another key than the one that signed".into());
    }
    Ok(hex::encode(Sha256::digest(certificate)))
}

/// The digest a v2 signature is over: of the files, their list, and the archive's end as it
/// was before the signing block moved the list down. Each part is taken 1 MB at a time.
fn content_digest(files: &[u8], list: &[u8], end: &[u8], list_at: u32) -> [u8; 32] {
    let mut end = end.to_vec();
    end[16..20].copy_from_slice(&list_at.to_le_bytes());
    let chunks: Vec<&[u8]> = [files, list, &end].into_iter().flat_map(|part| part.chunks(1 << 20)).collect();
    let mut all = Sha256::new();
    all.update([0x5a]);
    all.update((chunks.len() as u32).to_le_bytes());
    for chunk in chunks {
        let mut one = Sha256::new();
        one.update([0xa5]);
        one.update((chunk.len() as u32).to_le_bytes());
        one.update(chunk);
        all.update(one.finalize());
    }
    all.finalize().into()
}

fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn le64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at.checked_add(8)?)?.try_into().ok()?))
}

/// Takes a number off the front.
fn number(bytes: &mut &[u8]) -> Option<u32> {
    let number = le32(bytes, 0)?;
    *bytes = &bytes[4..];
    Some(number)
}

/// Takes what a length before it says off the front.
fn part<'a>(bytes: &mut &'a [u8]) -> Option<&'a [u8]> {
    let length = number(bytes)? as usize;
    let (taken, rest) = bytes.split_at_checked(length)?;
    *bytes = rest;
    Some(taken)
}

fn verify_files(files: &Files, pinned: &str) -> Result<(), VerifyError> {
    let manifest = files.get(MANIFEST).ok_or(VerifyError::Unsigned)?;
    let mut other_keys = Vec::new();
    let mut broken = None;
    for (name, block) in files {
        let Some(base) = name.strip_suffix(".RSA").filter(|_| is_signature_file(name)) else { continue };
        let Some(sf) = files.get(&format!("{base}.SF")) else { continue };
        match signer(block, sf) {
            Ok(fingerprint) if fingerprint == pinned => {
                check_signature_file(sf, manifest)?;
                return check_manifest(manifest, files);
            }
            Ok(fingerprint) => other_keys.push(fingerprint),
            Err(why) => broken = Some(why),
        }
    }
    Err(match (other_keys.is_empty(), broken) {
        (false, _) => VerifyError::WrongKey(other_keys),
        (true, Some(why)) => VerifyError::Invalid(why),
        (true, None) => VerifyError::Unsigned,
    })
}

fn invalid(why: impl Into<String>) -> VerifyError {
    VerifyError::Invalid(why.into())
}

/// Every file in the archive, by name. Fails on anything two zip readers could see differently.
fn read_entries(jar: &[u8]) -> Result<Files, VerifyError> {
    let mut zip = zip::ZipArchive::new(Cursor::new(jar)).map_err(|e| invalid(format!("not a zip archive: {e}")))?;
    // A reader that folds repeated names together would hide the copy the JVM might load.
    if declared_entries(jar) != Some(zip.len()) {
        return Err(invalid("the archive has repeated or hidden entries"));
    }
    let mut files = Files::new();
    let mut total = 0u64;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|e| invalid(format!("unreadable entry: {e}")))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().map_err(|e| invalid(format!("unreadable entry name: {e}")))?.into_owned();
        let mut data = Vec::new();
        (&mut entry).take(MAX_UNPACKED - total + 1).read_to_end(&mut data).map_err(|e| invalid(format!("unreadable entry {name}: {e}")))?;
        total += data.len() as u64;
        if total > MAX_UNPACKED {
            return Err(invalid("the archive unpacks to too much data"));
        }
        if files.insert(name.clone(), data).is_some() {
            return Err(invalid(format!("the archive holds {name} twice")));
        }
    }
    Ok(files)
}

/// The entry count in the end-of-central-directory record. None when the archive ends
/// in no such record, or holds more than one place that could be it: readers do not
/// agree on which of them counts.
fn declared_entries(jar: &[u8]) -> Option<usize> {
    let record = &jar[end_record(jar)?..];
    Some(u16::from_le_bytes([record[10], record[11]]) as usize)
}

/// Where the archive's end-of-central-directory record starts, when it is the only one.
fn end_record(jar: &[u8]) -> Option<usize> {
    const RECORD: usize = 22;
    let last = jar.len().checked_sub(RECORD)?;
    let mut marks = (last.saturating_sub(0xFFFF)..=last).filter(|at| jar[*at..*at + 4] == [0x50, 0x4b, 0x05, 0x06]);
    let (at, None) = (marks.next()?, marks.next()) else { return None };
    let record = &jar[at..];
    let comment = u16::from_le_bytes([record[20], record[21]]) as usize;
    (RECORD + comment == record.len()).then_some(at)
}

/// Files that carry the signature itself and so cannot be covered by it.
fn is_signature_file(name: &str) -> bool {
    let Some(file) = name.strip_prefix("META-INF/") else { return false };
    !file.contains('/') && (file == "MANIFEST.MF" || [".SF", ".RSA", ".DSA", ".EC"].iter().any(|ext| file.ends_with(ext)))
}

/// Verifies a PKCS#7 signer block against its .SF file and returns the fingerprint of the certificate that signed it.
fn signer(block: &[u8], sf: &[u8]) -> Result<String, String> {
    let info = ContentInfo::from_der(block).map_err(|e| format!("unreadable signature block: {e}"))?;
    if info.content_type != SIGNED_DATA {
        return Err("the signature block is not PKCS#7 signed data".into());
    }
    let content = info.content.to_der().map_err(|e| e.to_string())?;
    let signed = SignedData::from_der(&content).map_err(|e| format!("unreadable signature block: {e}"))?;
    let certificates = signed.certificates.as_ref().ok_or("the signature block carries no certificate")?;

    for signer in signed.signer_infos.0.iter() {
        let Some(message) = signed_message(signer, sf)? else { continue };
        let Ok(signature) = Signature::try_from(signer.signature.as_bytes()) else { continue };
        for choice in certificates.0.iter() {
            let CertificateChoices::Certificate(certificate) = choice else { continue };
            let Ok(key_der) = certificate.tbs_certificate.subject_public_key_info.to_der() else { continue };
            let Ok(key) = PublicKey::from_public_key_der(&key_der) else { continue };
            if VerifyingKey::<Sha256>::new(key).verify(&message, &signature).is_ok() {
                let der = certificate.to_der().map_err(|e| e.to_string())?;
                return Ok(hex::encode(Sha256::digest(der)));
            }
        }
    }
    Err("no valid SHA-256 RSA signature over the signature file".into())
}

/// The bytes a signer signed, or None when it uses algorithms this check does not handle.
fn signed_message(signer: &SignerInfo, sf: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let algorithm = signer.signature_algorithm.oid;
    if signer.digest_alg.oid != SHA256 || (algorithm != RSA && algorithm != SHA256_WITH_RSA) {
        return Ok(None);
    }
    // Without signed attributes the signature is over the file itself. With them it is
    // over the attributes, which must then name the file's digest.
    let Some(attributes) = &signer.signed_attrs else { return Ok(Some(sf.to_vec())) };
    let digest = Sha256::digest(sf);
    let names_file = attributes.iter().any(|a| a.oid == MESSAGE_DIGEST && a.values.iter().any(|value| value.value() == digest.as_slice()));
    if !names_file {
        return Err("the signed attributes do not match the signature file".into());
    }
    attributes.to_der().map(Some).map_err(|e| e.to_string())
}

fn check_signature_file(sf: &[u8], manifest: &[u8]) -> Result<(), VerifyError> {
    let sections = parse_sections(sf);
    let main = sections.first().ok_or_else(|| invalid("the signature file is empty"))?;
    let digest = attribute(main, "SHA-256-Digest-Manifest").ok_or_else(|| invalid("the signature file has no SHA-256 digest of the manifest"))?;
    if !digest_matches(digest, manifest) {
        return Err(invalid("MANIFEST.MF was changed after signing"));
    }
    Ok(())
}

fn check_manifest(manifest: &[u8], files: &Files) -> Result<(), VerifyError> {
    let sections = parse_sections(manifest);
    let digests: HashMap<&str, &str> = sections.iter().skip(1).filter_map(|s| Some((attribute(s, "Name")?, attribute(s, "SHA-256-Digest")?))).collect();
    for (name, data) in files {
        if is_signature_file(name) {
            continue;
        }
        match digests.get(name.as_str()) {
            Some(digest) if digest_matches(digest, data) => {}
            Some(_) => return Err(invalid(format!("{name} was changed after signing"))),
            None => return Err(invalid(format!("{name} is not covered by the signature"))),
        }
    }
    Ok(())
}

fn digest_matches(base64: &str, data: &[u8]) -> bool {
    STANDARD.decode(base64.trim()).is_ok_and(|want| want.as_slice() == Sha256::digest(data).as_slice())
}

fn attribute<'a>(section: &'a [(String, String)], name: &str) -> Option<&'a str> {
    section.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
}

/// Splits a manifest or signature file into sections of `key: value` lines.
/// A line break followed by one space continues the line before it.
fn parse_sections(data: &[u8]) -> Vec<Vec<(String, String)>> {
    let mut unfolded = Vec::with_capacity(data.len());
    let mut at = 0;
    while at < data.len() {
        let byte = data[at];
        at += 1;
        if byte != b'\r' && byte != b'\n' {
            unfolded.push(byte);
            continue;
        }
        if byte == b'\r' && data.get(at) == Some(&b'\n') {
            at += 1;
        }
        if data.get(at) == Some(&b' ') {
            at += 1;
        } else {
            unfolded.push(b'\n');
        }
    }

    let mut sections = Vec::new();
    let mut section = Vec::new();
    for line in String::from_utf8_lossy(&unfolded).split('\n') {
        if line.is_empty() {
            if !section.is_empty() {
                sections.push(std::mem::take(&mut section));
            }
        } else if let Some((key, value)) = line.split_once(": ") {
            section.push((key.to_owned(), value.to_owned()));
        }
    }
    if !section.is_empty() {
        sections.push(section);
    }
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_archive_ends_in_one_record_only() {
        let end = |entries: u16| {
            let mut record: Vec<u8> = vec![0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, 0, 0];
            record.extend(entries.to_le_bytes());
            record.extend([0u8; 10]);
            record
        };
        assert_eq!(declared_entries(&end(3)), Some(3));
        assert_eq!(declared_entries(&[end(1), end(3)].concat()), None, "two readers could each go by another");
        assert_eq!(declared_entries(&[end(3), vec![0]].concat()), None, "bytes after the record that its comment does not cover");
    }

    // Built by tests/fixtures/make.py with a throwaway key.
    const PLAIN: &[u8] = include_bytes!("../../tests/fixtures/signed.jar");
    const WITH_ATTRIBUTES: &[u8] = include_bytes!("../../tests/fixtures/signed-attrs.jar");
    const PACKAGE: &[u8] = include_bytes!("../../tests/fixtures/signed.apk");
    const CLASS: &str = "example/Main.class";

    fn key() -> &'static str {
        include_str!("../../tests/fixtures/fingerprint.txt").trim()
    }

    fn files() -> Files {
        read_entries(PLAIN).unwrap()
    }

    #[test]
    fn accepts_a_signed_jar() {
        assert_eq!(verify_jar(PLAIN, key()), Ok(()));
        assert_eq!(verify_jar(WITH_ATTRIBUTES, key()), Ok(()));
    }

    #[test]
    fn accepts_a_signed_package_and_names_its_signer() {
        assert_eq!(verify_apk(PACKAGE, key()), Ok(()));
        assert_eq!(verify_apk(PACKAGE, &"0".repeat(64)), Err(VerifyError::WrongKey(vec![key().to_owned()])));
        assert_eq!(signers(PACKAGE), [key()]);
        assert_eq!(signers(PLAIN), [key()]);
        assert!(signers(b"neither").is_empty());
    }

    #[test]
    fn refuses_a_package_with_any_byte_changed() {
        // Every byte of the small file, one at a time: in its files, the signing block, the list and the end.
        for at in 0..PACKAGE.len() {
            let mut changed = PACKAGE.to_vec();
            changed[at] ^= 1;
            assert!(verify_apk(&changed, key()).is_err(), "byte {at} of {}", PACKAGE.len());
        }
        for more in [&b"x"[..], &[0u8; 30]] {
            assert!(verify_apk(&[PACKAGE, more].concat(), key()).is_err());
        }
        for length in [0, 10, 30, PACKAGE.len() / 2, PACKAGE.len() - 1] {
            assert!(verify_apk(&PACKAGE[..length], key()).is_err());
        }
        // A package that is signed the jar's way only.
        assert_eq!(verify_apk(PLAIN, key()), Err(VerifyError::Unsigned));
    }

    #[test]
    fn refuses_another_key() {
        assert_eq!(verify_jar(PLAIN, &"0".repeat(64)), Err(VerifyError::WrongKey(vec![key().to_owned()])));
    }

    #[test]
    fn refuses_a_changed_file() {
        let mut files = files();
        files.get_mut(CLASS).unwrap().push(0);
        assert!(matches!(verify_files(&files, key()), Err(VerifyError::Invalid(why)) if why.contains("changed after signing")));
    }

    #[test]
    fn refuses_an_added_file() {
        let mut files = files();
        files.insert("example/Extra.class".into(), b"added".to_vec());
        assert!(matches!(verify_files(&files, key()), Err(VerifyError::Invalid(why)) if why.contains("not covered")));
    }

    #[test]
    fn refuses_a_rewritten_manifest() {
        let mut files = files();
        files.insert(CLASS.into(), b"other code".to_vec());
        let manifest = String::from_utf8(files[MANIFEST].clone()).unwrap();
        let old = STANDARD.encode(Sha256::digest(&read_entries(PLAIN).unwrap()[CLASS]));
        let new = STANDARD.encode(Sha256::digest(b"other code"));
        assert!(manifest.contains(&old));
        files.insert(MANIFEST.into(), manifest.replace(&old, &new).into_bytes());
        assert_eq!(verify_files(&files, key()), Err(invalid("MANIFEST.MF was changed after signing")));
    }

    #[test]
    fn refuses_a_rewritten_signature_file() {
        for jar in [PLAIN, WITH_ATTRIBUTES] {
            let mut files = read_entries(jar).unwrap();
            files.get_mut("META-INF/CERT.SF").unwrap().extend_from_slice(b"\r\n");
            assert!(matches!(verify_files(&files, key()), Err(VerifyError::Invalid(_))));
        }
    }

    #[test]
    fn refuses_an_unsigned_jar() {
        let mut files = files();
        files.remove("META-INF/CERT.RSA");
        assert_eq!(verify_files(&files, key()), Err(VerifyError::Unsigned));
        assert!(matches!(verify_jar(b"not a zip", key()), Err(VerifyError::Invalid(_))));
    }

    #[test]
    fn counts_entries_and_unfolds_lines() {
        assert_eq!(declared_entries(PLAIN), Some(files().len()));
        let sections = parse_sections(b"Manifest-Version: 1.0\r\n\r\nName: a/very/long/na\r\n me.class\r\nSHA-256-Digest: abc\n\n");
        assert_eq!(sections.len(), 2);
        assert_eq!(attribute(&sections[1], "name"), Some("a/very/long/name.class"));
        // The fixture has a name long enough to be folded, and it still has to match.
        assert!(files().keys().any(|name| name.len() > 72));
    }
}
