//! The one way the backend opens a ZIP (security-review-2026-10-06.md SR-33,
//! security-review-2026-10-10.md SD-4).
//!
//! `ZipArchive::new` reserves a record (about 200 bytes) for every entry the
//! end of the central directory claims, before it reads any of them. zip's
//! own checks let a ZIP64 end record claim about one entry per 47 bytes of
//! file, so a file of a few GB asked for several times its size at once, and
//! a refused allocation aborts the whole backend (Web, WebDAV and FUSE
//! together). So the end records are read here first. An archive that claims
//! more entries than its size can hold, or more than [`MAX_ENTRIES`], is
//! refused before zip sees it.
//!
//! zip looks for the end record backwards from the end of the file and
//! takes the first one that holds together. This reads every candidate near
//! the end and goes by the largest claim among them, so it never judges by
//! a smaller count than zip would use.
//!
//! The count alone does not bound what `ZipArchive::new` takes. Each entry's
//! name, extra field and comment may be 64 KiB, zip keeps the name three
//! times over, and a file of 1 GiB filled with such entries made one open take
//! about three times the file in memory (SD-4). zip does not look at the
//! central directory's declared size (it looks for the first entry header at
//! or after the offset the end record names, then reads the claimed number of
//! entries one after the other), so a cap on the declared size alone is
//! bypassed by declaring a small one. So the entries are walked here the way
//! zip walks them, adding up what they hold, and a directory past
//! [`MAX_DIRECTORY_BYTES`] is not opened. The declared size is refused too,
//! for an archive that says honestly how big it is.

use std::io::{BufReader, Read, Seek, SeekFrom};

/// The most entries a ZIP may list: a few tens of MB of zip's records.
pub const MAX_ENTRIES: u64 = 200_000;
/// The most the central directory may take in the file (every entry's header,
/// name, extra field and comment). zip holds each name three times over, so an
/// open takes up to a few times this.
pub const MAX_DIRECTORY_BYTES: u64 = 32 * 1024 * 1024;
const CENTRAL_HEADER_SIGNATURE: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
const CENTRAL_HEADER_LEN: usize = 46;
/// How far past the offset an end record names zip is let look for the first
/// entry header (it looks for the first one, so the bytes in front of the
/// archive - a self-extractor's stub - are searched through).
const HEADER_SEARCH_WINDOW: u64 = 64 * 1024 * 1024;
/// The least room one entry takes in the file: a local header and a central
/// one, with an empty name.
const MIN_ENTRY_BYTES: u64 = 30 + 46;
const EOCD_SIGNATURE: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
const EOCD64_SIGNATURE: [u8; 4] = [0x50, 0x4b, 0x06, 0x06];
const LOCATOR_SIGNATURE: [u8; 4] = [0x50, 0x4b, 0x06, 0x07];
const EOCD_LEN: usize = 22;
const LOCATOR_LEN: usize = 20;
const EOCD64_LEN: usize = 56;
/// How far from the end the end record is looked for: past the longest
/// comment, with room for bytes after it (Python writes some).
const TAIL_WINDOW: u64 = EOCD_LEN as u64 + u16::MAX as u64 + 64 * 1024;
/// How far before its locator a ZIP64 end record is looked for. zip searches
/// from the offset the locator names up to the locator; in a real archive
/// that is the record itself, or as far as the bytes put in front of the
/// archive (a self-extractor's stub).
const EOCD64_WINDOW: u64 = 4 * 1024 * 1024;

/// `reader` as a ZIP, once its end records claim no more entries than it can
/// hold and its central directory is no larger than [`MAX_DIRECTORY_BYTES`].
pub fn open<R: Read + Seek>(mut reader: R) -> Result<zip::ZipArchive<R>, String> {
    let size = reader.seek(SeekFrom::End(0)).map_err(|error| error.to_string())?;
    let claims = claims(&mut reader, size)?;
    let claimed = claims.iter().map(|claim| claim.count).max().unwrap_or(0);
    if claimed > MAX_ENTRIES {
        return Err(format!("the ZIP claims {claimed} entries; more than {MAX_ENTRIES} are not opened"));
    }
    if claimed.saturating_mul(MIN_ENTRY_BYTES) > size {
        return Err(format!("the ZIP claims {claimed} entries, more than its {size} bytes can hold"));
    }
    for claim in &claims {
        if claim.declared_size > MAX_DIRECTORY_BYTES {
            return Err(format!(
                "the ZIP's central directory is {} bytes; more than {MAX_DIRECTORY_BYTES} are not opened",
                claim.declared_size
            ));
        }
        if let Some(start) = claim.start {
            check_directory(&mut reader, start, claim.count)?;
        }
    }
    reader.seek(SeekFrom::Start(0)).map_err(|error| error.to_string())?;
    zip::ZipArchive::new(reader).map_err(|error| error.to_string())
}

/// What one end record leads zip to: how many entries, where it starts
/// reading them (when it can be told), and the directory size it declares.
struct Claim {
    count: u64,
    start: Option<u64>,
    declared_size: u64,
}

/// Walk the entries zip would read from `start`, up to `count` of them, and
/// refuse the directory when their headers, names, extra fields and comments
/// add up to more than [`MAX_DIRECTORY_BYTES`]. A header that is not one ends
/// the walk quietly: zip refuses such an archive itself.
fn check_directory<R: Read + Seek>(reader: &mut R, start: u64, count: u64) -> Result<(), String> {
    let mut walker = BufReader::with_capacity(64 * 1024, reader);
    walker.seek(SeekFrom::Start(start)).map_err(|error| error.to_string())?;
    let mut total = 0u64;
    for _ in 0..count {
        let mut header = [0u8; CENTRAL_HEADER_LEN];
        if walker.read_exact(&mut header).is_err() || header[..4] != CENTRAL_HEADER_SIGNATURE {
            return Ok(());
        }
        let variable = u16_at(&header, 28) + u16_at(&header, 30) + u16_at(&header, 32);
        total += CENTRAL_HEADER_LEN as u64 + variable;
        if total > MAX_DIRECTORY_BYTES {
            return Err(format!(
                "the ZIP's central directory holds more than {MAX_DIRECTORY_BYTES} bytes of entries; it is not opened"
            ));
        }
        if walker.seek_relative(variable as i64).is_err() {
            return Ok(());
        }
    }
    Ok(())
}

/// Where the first entry header is, looking from `from` up to `end`, as zip
/// looks for it. `None` when there is none within the search window.
fn first_central_header<R: Read + Seek>(reader: &mut R, from: u64, end: u64) -> Result<Option<u64>, String> {
    let end = end.min(from.saturating_add(HEADER_SEARCH_WINDOW));
    let mut at = from;
    const BLOCK: usize = 64 * 1024;
    while at < end {
        let len = ((end - at) as usize).min(BLOCK + 3);
        let block = read_at(reader, at, len)?;
        if let Some(found) = block.windows(4).position(|window| window == CENTRAL_HEADER_SIGNATURE) {
            return Ok(Some(at + found as u64));
        }
        if block.len() < len || len <= 3 {
            break;
        }
        // The next block starts 3 bytes early, so a signature that straddles
        // the boundary is found.
        at += (len - 3) as u64;
    }
    Ok(None)
}

fn read_at<R: Read + Seek>(reader: &mut R, offset: u64, len: usize) -> Result<Vec<u8>, String> {
    reader.seek(SeekFrom::Start(offset)).map_err(|error| error.to_string())?;
    let mut buffer = Vec::with_capacity(len);
    reader
        .take(len as u64)
        .read_to_end(&mut buffer)
        .map_err(|error| error.to_string())?;
    Ok(buffer)
}

fn u16_at(bytes: &[u8], at: usize) -> u64 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]]) as u64
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    let mut word = [0u8; 8];
    word.copy_from_slice(&bytes[at..at + 8]);
    u64::from_le_bytes(word)
}

/// What every end record near the end of the file leads zip to.
fn claims<R: Read + Seek>(reader: &mut R, size: u64) -> Result<Vec<Claim>, String> {
    let tail_start = size.saturating_sub(TAIL_WINDOW);
    let tail = read_at(reader, tail_start, (size - tail_start) as usize)?;
    let mut claims = Vec::new();
    let mut found_end_record = false;
    for at in (0..tail.len().saturating_sub(EOCD_LEN - 1)).rev() {
        if tail[at..at + 4] != EOCD_SIGNATURE {
            continue;
        }
        let record = &tail[at..at + EOCD_LEN];
        let position = tail_start + at as u64;
        // zip's own test: the comment ends inside the file.
        if position + EOCD_LEN as u64 + u16_at(record, 20) > size {
            continue;
        }
        found_end_record = true;
        // 0xFFFF says "see the ZIP64 record"; zip then takes that record's.
        let count16 = u16_at(record, 8).max(u16_at(record, 10));
        let records = zip64_records(reader, position)?;
        if records.is_empty() {
            let relative_offset = u32_at(record, 16);
            let start = if count16 > 0 && relative_offset < position {
                first_central_header(reader, relative_offset, position)?
            } else {
                None
            };
            claims.push(Claim { count: count16, start, declared_size: u32_at(record, 12) });
        }
        for found in records {
            let count = if count16 == u16::MAX as u64 { found.count } else { count16.max(found.count) };
            claims.push(Claim { count, start: found.start, declared_size: found.declared_size });
        }
    }
    if found_end_record {
        Ok(claims)
    } else {
        Err("no end of central directory near the end of the file".to_string())
    }
}

fn u32_at(bytes: &[u8], at: usize) -> u64 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as u64
}

/// The ZIP64 end records the locator before the end record at `eocd_position`
/// can lead zip to, if there is a locator.
fn zip64_records<R: Read + Seek>(reader: &mut R, eocd_position: u64) -> Result<Vec<Claim>, String> {
    let Some(locator_position) = eocd_position.checked_sub(LOCATOR_LEN as u64) else {
        return Ok(Vec::new());
    };
    let locator = read_at(reader, locator_position, LOCATOR_LEN)?;
    if locator.len() < LOCATOR_LEN || locator[..4] != LOCATOR_SIGNATURE {
        return Ok(Vec::new());
    }
    let named = u64_at(&locator, 8);
    if named >= locator_position {
        // zip refuses this locator.
        return Ok(Vec::new());
    }
    if locator_position - named > EOCD64_WINDOW {
        return Err("the ZIP64 end record is too far from where its locator says".to_string());
    }
    let region = read_at(reader, named, (locator_position - named) as usize)?;
    let mut found = Vec::new();
    for at in 0..region.len().saturating_sub(EOCD64_LEN - 1) {
        if region[at..at + 4] == EOCD64_SIGNATURE {
            let record = &region[at..at + EOCD64_LEN];
            // zip reads the entries from the offset the record names, moved by
            // how far this record is from where the locator said it would be.
            let shifted = at as u64;
            found.push(Claim {
                count: u64_at(record, 24).max(u64_at(record, 32)),
                start: u64_at(record, 48).checked_add(shifted),
                declared_size: u64_at(record, 40),
            });
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    /// A ZIP64 end: the record claiming `count` entries at `eocd64_offset`,
    /// its locator, and the 32-bit end record that sends zip to them.
    fn zip64_end(count: u64, eocd64_offset: u64) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(EOCD64_SIGNATURE);
        out.extend(44u64.to_le_bytes()); // size of the rest of the record
        out.extend(45u16.to_le_bytes());
        out.extend(45u16.to_le_bytes());
        out.extend(0u32.to_le_bytes()); // this disk
        out.extend(0u32.to_le_bytes()); // disk with the directory
        out.extend(count.to_le_bytes()); // entries on this disk
        out.extend(count.to_le_bytes()); // entries
        out.extend(0u64.to_le_bytes()); // directory size
        out.extend(0u64.to_le_bytes()); // directory offset
        out.extend(LOCATOR_SIGNATURE);
        out.extend(0u32.to_le_bytes());
        out.extend(eocd64_offset.to_le_bytes());
        out.extend(1u32.to_le_bytes());
        out.extend(EOCD_SIGNATURE);
        out.extend([0xff; 16]);
        out.extend(0u16.to_le_bytes());
        out
    }

    #[test]
    fn an_ordinary_zip_opens() {
        let mut bytes = Vec::new();
        {
            let mut writer = zip::ZipWriter::new(Cursor::new(&mut bytes));
            for name in ["a.txt", "b/c.txt"] {
                writer.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
                writer.write_all(b"hello").unwrap();
            }
            writer.finish().unwrap();
        }
        let archive = open(Cursor::new(bytes)).unwrap();
        assert_eq!(archive.len(), 2);
    }

    /// One entry claimed per 47 bytes of junk: zip's own checks pass it (and
    /// reserve a record for each); here it is refused, as it cannot hold that
    /// many entries.
    #[test]
    fn a_claim_the_file_cannot_hold_is_refused() {
        let junk = 1024 * 1024;
        let count = junk as u64 / 47;
        let mut bytes = vec![0u8; junk];
        bytes.extend(zip64_end(count, junk as u64));
        let error = open(Cursor::new(bytes)).unwrap_err();
        assert!(error.contains("more than its"), "{error}");
    }

    /// A claim past the cap, in a (sparse) file big enough to hold it.
    #[test]
    fn a_claim_past_the_cap_is_refused() {
        let path = std::env::temp_dir().join(format!("rag-zip-cap-{}.zip", uuid::Uuid::new_v4()));
        let count = MAX_ENTRIES + 1;
        let offset = count * MIN_ENTRY_BYTES;
        let mut file = std::fs::File::create(&path).unwrap();
        file.seek(SeekFrom::Start(offset)).unwrap();
        file.write_all(&zip64_end(count, offset)).unwrap();
        drop(file);
        let error = open(std::fs::File::open(&path).unwrap()).unwrap_err();
        assert!(error.contains("are not opened"), "{error}");
        std::fs::remove_file(&path).unwrap();
    }

    /// A record zip would find by searching from where the locator points
    /// counts too, not only the one right before the locator.
    #[test]
    fn every_record_zip_could_find_counts() {
        let junk = 4096;
        let mut bytes = vec![0u8; junk];
        // A big claim at the named offset, then padding, then a small one.
        bytes.extend(&zip64_end(1_000_000, 0)[..EOCD64_LEN]);
        bytes.extend(vec![0u8; 100]);
        let small = zip64_end(1, junk as u64);
        bytes.extend(&small);
        let error = open(Cursor::new(bytes)).unwrap_err();
        assert!(error.contains("claims 1000000 entries"), "{error}");
    }

    /// A ZIP of `count` empty entries whose names are `name_len` bytes long.
    fn zip_of_names(count: usize, name_len: usize) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for n in 0..count {
            let mut name = format!("{n:08}");
            name.push_str(&"x".repeat(name_len.saturating_sub(name.len())));
            writer.start_file(name, options).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    /// SD-4: names of 60 KB each, in a directory past the cap. The count is
    /// small and the file is no bigger than its entries, so only the size of
    /// the directory says what it would take.
    #[test]
    fn a_directory_of_long_names_is_refused() {
        let bytes = zip_of_names(600, 60_000);
        assert!(bytes.len() as u64 > MAX_DIRECTORY_BYTES);
        let error = open(Cursor::new(bytes)).unwrap_err();
        assert!(error.contains("central directory"), "{error}");
    }

    /// zip does not look at the directory size the end record declares, so a
    /// size declared as 0 changes nothing for it - and must change nothing
    /// here: the entries are measured as they are.
    #[test]
    fn a_directory_that_declares_a_small_size_is_measured_all_the_same() {
        let mut bytes = zip_of_names(600, 60_000);
        let eocd = bytes.len() - EOCD_LEN;
        assert_eq!(bytes[eocd..eocd + 4], EOCD_SIGNATURE);
        bytes[eocd + 12..eocd + 16].copy_from_slice(&0u32.to_le_bytes());
        // The premise: zip opens it, and reads all of it.
        let unchecked = zip::ZipArchive::new(Cursor::new(bytes.clone())).unwrap();
        assert_eq!(unchecked.len(), 600);
        let error = open(Cursor::new(bytes)).unwrap_err();
        assert!(error.contains("central directory"), "{error}");
    }

    /// The honest declaration is refused before the walk.
    #[test]
    fn a_declared_size_past_the_cap_is_refused() {
        let mut bytes = zip_of_names(2, 10);
        let eocd = bytes.len() - EOCD_LEN;
        bytes[eocd + 12..eocd + 16].copy_from_slice(&((MAX_DIRECTORY_BYTES + 1) as u32).to_le_bytes());
        let error = open(Cursor::new(bytes)).unwrap_err();
        assert!(error.contains("central directory is"), "{error}");
    }

    /// An archive with a lot of ordinary entries - past 65535, so with ZIP64
    /// end records - and bytes in front of it (a self-extractor's stub) opens.
    #[test]
    fn a_big_zip64_archive_behind_a_stub_opens() {
        let zip = zip_of_names(70_000, 40);
        let mut bytes = vec![0xAAu8; 200_000];
        bytes.extend(&zip);
        let archive = open(Cursor::new(bytes)).unwrap();
        assert_eq!(archive.len(), 70_000);
    }

    /// The same ZIP64 archive with names long enough to pass the cap is
    /// refused, and the walk starts where zip starts (behind the stub).
    #[test]
    fn a_zip64_directory_of_long_names_behind_a_stub_is_refused() {
        let zip = zip_of_names(66_000, 520);
        let mut bytes = vec![0xAAu8; 100_000];
        bytes.extend(&zip);
        let error = open(Cursor::new(bytes)).unwrap_err();
        assert!(error.contains("central directory"), "{error}");
    }

    /// The walk finds the entries of a ZIP64 directory by itself, behind a
    /// stub and with the declared sizes zeroed.
    #[test]
    fn a_zip64_directory_that_declares_nothing_is_still_measured() {
        let zip = zip_of_names(66_000, 520);
        let mut bytes = vec![0xAAu8; 100_000];
        bytes.extend(&zip);
        let record = bytes.windows(4).rposition(|window| window == EOCD64_SIGNATURE).unwrap();
        bytes[record + 40..record + 48].copy_from_slice(&0u64.to_le_bytes());
        let eocd = bytes.len() - EOCD_LEN;
        bytes[eocd + 12..eocd + 16].copy_from_slice(&0u32.to_le_bytes());
        // zip itself opens it (and holds all of it), behind the stub.
        assert_eq!(zip::ZipArchive::new(Cursor::new(bytes.clone())).unwrap().len(), 66_000);
        let error = open(Cursor::new(bytes)).unwrap_err();
        assert!(error.contains("holds more than"), "{error}");
    }

    #[test]
    fn a_file_without_an_end_record_is_refused() {
        assert!(open(Cursor::new(vec![0u8; 1000])).is_err());
    }

    /// No other code opens a ZIP itself.
    #[test]
    fn every_zip_is_opened_here() {
        use crate::source_scan::{production_lines, rust_sources};
        let mut found = Vec::new();
        for (rel, path) in rust_sources() {
            if rel == "core/src/zip_open.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for (n, line) in production_lines(&text) {
                if line.contains("ZipArchive::new") || line.contains("ZipArchive::with_config") {
                    found.push(format!("{rel}:{}: {}", n + 1, line.trim()));
                }
            }
        }
        assert!(found.is_empty(), "open ZIPs with zip_open::open:\n{}", found.join("\n"));
    }
}
