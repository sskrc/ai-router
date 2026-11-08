//! The file store: what it keeps, for whom, for how long, and what it refuses.

use super::*;
use crate::db::test_dir;
use ai_router_core::ai_service_client::mock::{png_bytes, wav_bytes};

struct Fixture {
    store: FileStore,
    dir: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fixture_with(config: FilesConfig) -> Fixture {
    let dir = test_dir();
    let store = FileStore::open(Db::open_in_memory(), dir.join("files"), config).unwrap();
    Fixture { store, dir }
}

fn fixture() -> Fixture {
    fixture_with(FilesConfig::default())
}

fn policy(bytes: u64, ttl: u64) -> Policy {
    Policy::parse(&format!(r#"{{"files_bytes": {bytes}, "files_ttl_seconds": {ttl}}}"#)).unwrap()
}

async fn spooled(store: &FileStore, policy: &Policy, bytes: &[u8]) -> std::result::Result<Spooled, FileError> {
    let place = store.begin_upload("t-test", policy)?;
    let mut spool = store.receive(&place, policy).await?;
    // In two pieces: a file arrives in chunks.
    let (a, b) = bytes.split_at(bytes.len() / 2);
    spool.write(a).await?;
    spool.write(b).await?;
    spool.finish().await
}

async fn upload(f: &Fixture, owner: &str, policy: &Policy, name: &str, bytes: &[u8]) -> std::result::Result<FileRecord, FileError> {
    let spooled = spooled(&f.store, policy, bytes).await?;
    f.store.commit_upload(owner, policy, spooled, name).await
}

fn temp_files(f: &Fixture) -> usize {
    std::fs::read_dir(f.dir.join("files").join("tmp")).map(|entries| entries.count()).unwrap_or(0)
}

fn copies(f: &Fixture) -> usize {
    let mut count = 0;
    for shard in std::fs::read_dir(f.dir.join("files").join("blobs")).unwrap().flatten() {
        count += std::fs::read_dir(shard.path()).unwrap().count();
    }
    count
}

/// An upload is kept, found by its holder, and read back as it was sent; its
/// kind is what its bytes are, not what it was called.
#[tokio::test]
async fn an_upload_is_kept_for_its_holder_and_read_back() {
    let f = fixture();
    let policy = policy(1 << 20, 3600);
    let sound = wav_bytes(4800);
    let record = upload(&f, "t1", &policy, "../../etc/talk.mp3", &sound).await.unwrap();
    assert_eq!((record.kind, record.mime.as_str(), record.name.as_str(), record.bytes), (Kind::Audio, "audio/wav", "talk.mp3", sound.len() as u64));
    assert!(record.id.starts_with("file_") && record.id.len() == 29);
    assert_eq!(record.sha256, hex::encode(Sha256::digest(&sound)));
    let found = f.store.get("t1", &record.id).await.unwrap();
    assert_eq!(found, record);
    assert_eq!(f.store.read(&found, 1 << 20).await.unwrap(), sound);
    assert!(matches!(f.store.read(&found, 10).await, Err(FileError::TooLarge)));
    assert_eq!(f.store.list("t1", 10).await.0.len(), 1);
    assert_eq!(temp_files(&f), 0, "the received file moved into the store");
    let shown = record.json();
    assert_eq!((shown["object"].as_str(), shown["purpose"].as_str(), shown["kind"].as_str()), (Some("file"), Some("input"), Some("audio")));
}

/// A file is read by the holder only: another token is told it is not there,
/// and cannot delete it, list it or find it by its content.
#[tokio::test]
async fn another_holder_cannot_read_list_or_delete_a_file() {
    let f = fixture();
    let policy = policy(1 << 20, 3600);
    let png = png_bytes(8, 8);
    let mine = upload(&f, "t1", &policy, "a.png", &png).await.unwrap();
    assert!(f.store.get("t2", &mine.id).await.is_none());
    assert!(f.store.list("t2", 10).await.0.is_empty());
    assert!(!f.store.delete("t2", &mine.id).await);
    assert!(f.store.get("t1", &mine.id).await.is_some(), "still there after the other's attempt");
    // The same content from the other holder is its own file, with its own id and its own copy.
    let theirs = upload(&f, "t2", &policy, "a.png", &png).await.unwrap();
    assert_ne!(theirs.id, mine.id);
    assert_eq!(theirs.sha256, mine.sha256);
    assert_eq!(copies(&f), 2, "one copy for each holder");
    assert_ne!(f.store.path_of(&theirs), f.store.path_of(&mine));
    assert!(f.store.delete("t1", &mine.id).await);
    assert_eq!(copies(&f), 1, "the other holder's copy is his own");
    assert_eq!(f.store.read(&theirs, 1 << 20).await.unwrap(), png);
    assert!(f.store.delete("t2", &theirs.id).await);
    assert_eq!(copies(&f), 0, "nobody holds it, so it is gone");
}

/// A holder learns nothing of another's files by the store: the same content
/// another holder keeps takes as much room of the store's as any other bytes,
/// so near the store's limit it is refused (or makes room) as new bytes are,
/// and the answer is the same whether or not someone else has it.
#[tokio::test]
async fn a_holder_learns_nothing_of_anothers_files() {
    let config = FilesConfig { total_mb: 1, max_file_mb: 1, memo_mb: 1, ..FilesConfig::default() };
    let f = fixture_with(config);
    let policy = policy(10 << 20, 3600);
    let theirs = wav_bytes(300_000);
    upload(&f, "alice", &policy, "secret.wav", &theirs).await.unwrap();
    let held = f.store.held().await;
    // Bob has nothing to give up: the bytes Alice has and bytes nobody has are refused alike.
    let guessed = upload(&f, "bob", &policy, "guess.wav", &theirs).await;
    let fresh = upload(&f, "bob", &policy, "fresh.wav", &wav_bytes(300_001)).await;
    assert!(matches!(guessed, Err(FileError::Full)), "{guessed:?}");
    assert!(matches!(fresh, Err(FileError::Full)), "{fresh:?}");
    assert_eq!((f.store.held().await, copies(&f), temp_files(&f)), (held, 1, 0), "nothing of either was kept");
    // With room, his copy of the same bytes is his own and counts in the store.
    let small = wav_bytes(1000);
    upload(&f, "alice", &policy, "small.wav", &small).await.unwrap();
    let his = upload(&f, "bob", &policy, "small.wav", &small).await.unwrap();
    assert_eq!(f.store.held().await, held + 2 * small.len() as u64);
    assert_eq!(f.store.recounted().owners_of_one_copy, 1, "no copy is held by two holders");
    assert_eq!(f.store.read(&his, 1 << 20).await.unwrap(), small);
}

/// The same content from one holder is one file, whatever it is called; its
/// time is renewed.
#[tokio::test]
async fn the_same_content_from_one_holder_is_one_file() {
    let f = fixture();
    let policy = policy(1 << 20, 3600);
    let png = png_bytes(16, 16);
    let first = upload(&f, "t1", &policy, "one.png", &png).await.unwrap();
    let again = upload(&f, "t1", &policy, "two.png", &png).await.unwrap();
    assert_eq!(again.id, first.id);
    assert_eq!(f.store.list("t1", 10).await.0.len(), 1);
    assert_eq!(f.store.room_left("t1", &policy).await.unwrap(), (1 << 20) - png.len() as u64, "counted once");
    assert_eq!(temp_files(&f), 0);
}

/// What is not a sound or a picture is refused (whatever it is called), and
/// leaves nothing behind.
#[tokio::test]
async fn bytes_that_are_not_media_are_refused() {
    let f = fixture();
    let policy = policy(1 << 20, 3600);
    for bytes in [&b"#!/bin/sh\nrm -rf /\n"[..], b"MZ\x90\0\x03\0\0\0\0\0\0\0", b"<?xml version=\"1.0\"?><svg/>", b"\0\0\0\x20ftypheic\0\0\0\0\0\0\0\0"] {
        assert!(matches!(upload(&f, "t1", &policy, "photo.png", bytes).await, Err(FileError::Unsupported)));
    }
    assert!(f.store.list("t1", 10).await.0.is_empty());
    assert_eq!((temp_files(&f), copies(&f)), (0, 0));
}

/// A holder without room for files has none; one with some is held to it,
/// and a file is refused while it comes, not after.
#[tokio::test]
async fn the_holders_room_and_the_one_file_limit_are_kept() {
    let f = fixture_with(FilesConfig { total_mb: 10, max_file_mb: 1, memo_mb: 1, ..FilesConfig::default() });
    let png = png_bytes(16, 16);
    assert!(matches!(upload(&f, "t1", &policy(0, 3600), "a.png", &png).await, Err(FileError::NotAllowed)));

    let small = policy(png.len() as u64 + 100, 3600);
    upload(&f, "t1", &small, "a.png", &png).await.unwrap();
    let other = png_bytes(17, 16);
    assert!(matches!(upload(&f, "t1", &small, "b.png", &other).await, Err(FileError::Full)), "no room for a second");
    assert!(upload(&f, "t2", &small, "b.png", &other).await.is_ok(), "another holder has his own room");
    assert_eq!(temp_files(&f), 0, "what was refused is not kept");

    let mut spool = f.store.spool(u64::MAX).await.unwrap();
    spool.write(&vec![0u8; 1 << 20]).await.unwrap();
    assert!(matches!(spool.write(b"x").await, Err(FileError::TooLarge)), "a file past one file's limit");
    drop(spool);
    assert_eq!(temp_files(&f), 0, "a received file that is dropped is removed");
}

/// A file's time runs out: it is not found any more, and the sweep removes it
/// and its copy.
#[tokio::test]
async fn a_file_expires_and_is_swept() {
    let f = fixture();
    let policy = policy(1 << 20, 3600);
    let kept = upload(&f, "t1", &policy, "keep.png", &png_bytes(8, 8)).await.unwrap();
    let old = upload(&f, "t1", &policy, "old.png", &png_bytes(9, 8)).await.unwrap();
    f.store.age(&old.id).await;
    assert!(f.store.get("t1", &old.id).await.is_none(), "an expired file is not found");
    assert_eq!(f.store.list("t1", 10).await.0.len(), 1);
    assert_eq!(f.store.room_left("t1", &policy).await.unwrap(), (1 << 20) - kept.bytes, "and takes no room");
    assert_eq!(copies(&f), 2);
    assert_eq!(f.store.sweep().await, 1);
    assert_eq!(copies(&f), 1);
    assert!(f.store.get("t1", &kept.id).await.is_some());
}

/// Past the whole store's limit, the holder's own oldest files go, and no one else's: a holder
/// that fills the store makes room in its own files and cannot put another holder's out before
/// they run out (RS-7); one that has none of its own to give up is told the store is full.
#[tokio::test]
async fn past_the_stores_limit_the_holders_own_oldest_go() {
    // The store holds about three of these.
    let config = FilesConfig { total_mb: 1, max_file_mb: 1, memo_mb: 1, ..FilesConfig::default() };
    let f = fixture_with(config);
    let policy = policy(10 << 20, 3600);
    let nap = || tokio::time::sleep(std::time::Duration::from_millis(5));
    let t1_old = upload(&f, "t1", &policy, "1.wav", &wav_bytes(150_000)).await.unwrap();
    nap().await;
    let t2_only = upload(&f, "t2", &policy, "2.wav", &wav_bytes(149_000)).await.unwrap();
    nap().await;
    let t1_new = upload(&f, "t1", &policy, "3.wav", &wav_bytes(150_500)).await.unwrap();
    nap().await;
    // t1 fills the store again: its own oldest goes, t2's older file stays.
    let t1_third = upload(&f, "t1", &policy, "4.wav", &wav_bytes(151_000)).await.unwrap();
    assert!(f.store.get("t1", &t1_old.id).await.is_none(), "the holder's own oldest was removed to make room");
    assert!(f.store.get("t2", &t2_only.id).await.is_some(), "another holder's file stays, though it is older than the holder's others");
    assert!(f.store.get("t1", &t1_new.id).await.is_some() && f.store.get("t1", &t1_third.id).await.is_some());
    assert!(f.store.held().await <= 1 << 20);
    assert_eq!(copies(&f), 3, "the copy of the file that went went with it");
    // A holder with nothing of its own to give up has no room: the store says so, and removes nothing.
    nap().await;
    let refused = upload(&f, "t3", &policy, "5.wav", &wav_bytes(152_000)).await;
    assert!(matches!(refused, Err(FileError::Full)), "{refused:?}");
    assert!(f.store.get("t2", &t2_only.id).await.is_some() && f.store.get("t1", &t1_new.id).await.is_some());
}

/// A spool for what `token`'s request brings to work on, its place taken.
async fn spool_for(store: &FileStore, token: &str) -> std::result::Result<Spool, FileError> {
    let place = store.begin(token)?;
    store.spool_under(&place, u64::MAX).await
}

/// What is being received is counted by token and in all (RS-8): one token cannot have more than
/// `uploads_per_token` files coming at once, all the callers together cannot have more than `spool_mb`
/// in the temporary directory, and a place is given back when the file is kept or dropped.
#[tokio::test]
async fn files_being_received_are_limited_by_token_and_in_all() {
    let config = FilesConfig { total_mb: 10, max_file_mb: 1, memo_mb: 1, uploads_per_token: 2, spool_mb: Some(1), ..FilesConfig::default() };
    let f = fixture_with(config);
    let a = spool_for(&f.store, "t1").await.unwrap();
    let b = spool_for(&f.store, "t1").await.unwrap();
    assert!(matches!(spool_for(&f.store, "t1").await, Err(FileError::Busy)), "a third for the same token");
    assert!(matches!(f.store.begin_upload("t1", &policy(1 << 20, 60)), Err(FileError::Busy)), "an upload to keep counts with them");
    let mut other = spool_for(&f.store, "t2").await.expect("another token is not held back by the first");
    // A file dropped gives its place back.
    drop(a);
    let c = spool_for(&f.store, "t1").await.expect("the place came back");
    drop((b, c));
    // The room in all: two tokens each writing most of a megabyte cannot both.
    other.write(&vec![1u8; 600_000]).await.unwrap();
    let mut second = spool_for(&f.store, "t3").await.unwrap();
    let refused = second.write(&vec![2u8; 600_000]).await;
    assert!(matches!(refused, Err(FileError::Busy)), "{refused:?}");
    drop(second);
    // What was written is given back with the file: the room is there again.
    drop(other);
    let mut third = spool_for(&f.store, "t3").await.unwrap();
    third.write(&vec![3u8; 600_000]).await.unwrap();
    // A file received whole still counts until it is kept (here: dropped).
    let whole = third.finish().await.unwrap();
    let mut fourth = spool_for(&f.store, "t4").await.unwrap();
    assert!(matches!(fourth.write(&vec![4u8; 600_000]).await, Err(FileError::Busy)));
    drop(whole);
    assert_eq!(std::fs::read_dir(f.store.tmp_dir()).map(|dir| dir.count()).unwrap_or(0), 1, "only the fourth's file is left");
}

/// One token's uploads to keep hold no more than its own room together, so it cannot take the
/// room of every other's: with its places full and its room taken, another token's first bytes
/// still come in. The room in all is held besides, and what an upload held is given back when it
/// goes. What a request brings to work on is not held to the token's room for files (the token's
/// share is the whole room here: `one_token_takes_no_more_than_its_share` is about that).
#[tokio::test]
async fn one_tokens_uploads_hold_no_more_than_its_room() {
    let mb = 1u64 << 20;
    let config = FilesConfig { total_mb: 10, max_file_mb: 2, memo_mb: 1, uploads_per_token: 2, spool_mb: Some(3), spool_mb_per_token: Some(3), ..FilesConfig::default() };
    let f = fixture_with(config);
    let greedy = policy(2 * mb, 60);
    let receive = |policy: Policy, token: &'static str| {
        let store = f.store.clone();
        async move {
            let place = store.begin_upload(token, &policy)?;
            store.receive(&place, &policy).await
        }
    };
    let (mut one, mut two) = (receive(greedy.clone(), "t1").await.unwrap(), receive(greedy.clone(), "t1").await.unwrap());
    one.write(&vec![1u8; mb as usize]).await.unwrap();
    two.write(&vec![2u8; mb as usize]).await.unwrap();
    assert!(matches!(one.write(b"x").await, Err(FileError::Busy)), "the token's room, together");
    let other = policy(4 * mb, 60);
    let mut theirs = receive(other.clone(), "t2").await.unwrap();
    theirs.write(b"y").await.expect("another token's first byte comes in while the first holds all it may");
    theirs.write(&vec![3u8; mb as usize - 1]).await.unwrap();
    assert!(matches!(theirs.write(b"z").await, Err(FileError::Busy)), "the room in all (3 MiB)");
    drop((one, two));
    let mut again = receive(other, "t2").await.unwrap();
    again.write(&vec![4u8; mb as usize]).await.expect("what the first held was given back");
    drop((theirs, again));
    // A recording to transcribe is the form's to limit, not the room for files.
    let mut brought = spool_for(&f.store, "t1").await.unwrap();
    brought.write(&vec![5u8; (2 * mb) as usize]).await.expect("not held to the token's room for files");
    let mut kept = receive(greedy, "t1").await.unwrap();
    kept.write(&vec![6u8; mb as usize]).await.expect("nor counted in it");
}

/// One token takes no more than its share of what is being received (`spool_mb_per_token`), what
/// its calls bring to work on and its uploads to keep together, and whether or not it may keep
/// files: with its share taken, another token's first bytes still come in, and what it held is
/// given back when its files go (chat-product-split-v1b-2026-11-08.md).
#[tokio::test]
async fn one_token_takes_no_more_than_its_share() {
    let mb = 1usize << 20;
    // The share is a quarter of the room in all, and one file of the largest size: 1 MiB of 4.
    let config = FilesConfig { total_mb: 10, max_file_mb: 1, memo_mb: 1, uploads_per_token: 4, spool_mb: Some(4), ..FilesConfig::default() };
    let f = fixture_with(config);
    let (mut one, mut two) = (spool_for(&f.store, "index").await.unwrap(), spool_for(&f.store, "index").await.unwrap());
    one.write(&vec![1u8; mb / 2]).await.unwrap();
    two.write(&vec![2u8; mb / 2]).await.unwrap();
    assert!(matches!(two.write(b"x").await, Err(FileError::Busy)), "the token's share, its calls together");
    let keeping = policy(10 << 20, 60);
    let place = f.store.begin_upload("index", &keeping).unwrap();
    let mut kept = f.store.receive(&place, &keeping).await.unwrap();
    assert!(matches!(kept.write(b"y").await, Err(FileError::Busy)), "and its uploads to keep with them");
    let mut theirs = spool_for(&f.store, "app").await.unwrap();
    theirs.write(b"z").await.expect("another token's first byte comes in while the first holds all its share");
    theirs.write(&vec![3u8; mb - 1]).await.expect("and its own share");
    drop((one, kept));
    let mut again = spool_for(&f.store, "index").await.unwrap();
    again.write(&vec![4u8; mb / 2]).await.expect("what the first held was given back");
    assert!(matches!(again.write(b"w").await, Err(FileError::Busy)));
}

/// A holder keeps no more than `files_per_owner` files, its uploads and its jobs' outputs
/// together: past it a new file is `Full`, the same content again is not a new file, another
/// holder has its own count, and a file that goes (deleted, or run out) makes room for one.
#[tokio::test]
async fn a_holder_keeps_no_more_than_its_count_of_files() {
    let f = fixture_with(FilesConfig { files_per_owner: 3, ..FilesConfig::default() });
    let policy = policy(10 << 20, 3600);
    let mut kept = Vec::new();
    for width in 8..11 {
        kept.push(upload(&f, "t1", &policy, "a.png", &png_bytes(width, 8)).await.unwrap());
    }
    let refused = upload(&f, "t1", &policy, "d.png", &png_bytes(11, 8)).await;
    assert!(matches!(refused, Err(FileError::Full)), "{refused:?}");
    let output = f.store.temp_path().unwrap();
    std::fs::write(&output, "X:1\nT:t\n").unwrap();
    assert!(matches!(f.store.adopt_output("t1", &policy, output, "score.abc", Kind::Text, "text/vnd.abc", Some("job_1")).await, Err(FileError::Full)), "a job's output counts too");
    assert_eq!(upload(&f, "t1", &policy, "again.png", &png_bytes(8, 8)).await.unwrap().id, kept[0].id, "the same content is the same file");
    upload(&f, "t2", &policy, "d.png", &png_bytes(11, 8)).await.expect("another holder has its own count");
    assert!(f.store.delete("t1", &kept[1].id).await);
    upload(&f, "t1", &policy, "d.png", &png_bytes(11, 8)).await.expect("a deleted file makes room for one");
    f.store.age(&kept[2].id).await;
    upload(&f, "t1", &policy, "e.png", &png_bytes(12, 8)).await.expect("one that ran out does not count");
    assert_eq!((temp_files(&f), f.store.list("t1", 10).await.0.len()), (0, 3));
}

/// A list of a holder's files says whether there are more than it shows.
#[tokio::test]
async fn a_list_says_whether_there_are_more() {
    let f = fixture();
    let policy = policy(1 << 20, 3600);
    for width in 8..11 {
        upload(&f, "t1", &policy, "a.png", &png_bytes(width, 8)).await.unwrap();
    }
    let counts = |(files, more): (Vec<FileRecord>, bool)| (files.len(), more);
    assert_eq!(counts(f.store.list("t1", 2).await), (2, true));
    assert_eq!(counts(f.store.list("t1", 3).await), (3, false));
    assert_eq!(counts(f.store.list("t1", 10).await), (3, false));
    assert_eq!(counts(f.store.list("t2", 10).await), (0, false));
}

/// What the copies hold in all is kept with them and is what the rows hold, a copy once, after a
/// file is kept, the same content is kept again (renewed, or another file on the same copy), the
/// same content is another holder's, a file is deleted, a job's files go, the store's limit pushes
/// files out or refuses one, files run out and are swept, and when the store opens.
#[tokio::test]
async fn what_the_copies_hold_is_kept_with_them() {
    let config = FilesConfig { total_mb: 1, max_file_mb: 1, memo_mb: 1, ..FilesConfig::default() };
    let f = fixture_with(config.clone());
    let agrees = |store: &FileStore, held: u64| {
        let recount = store.recounted();
        assert_eq!((recount.counted, recount.held), (held, held), "the rows hold {}, the store says {}", recount.counted, recount.held);
        assert_eq!(recount.rows, recount.refs, "each copy's holder and count of rows");
    };
    let policy = policy(10 << 20, 3600);
    let output = |bytes: Vec<u8>, job: &'static str| {
        let store = f.store.clone();
        let policy = policy.clone();
        async move {
            let path = store.temp_path().unwrap();
            std::fs::write(&path, &bytes).unwrap();
            store.adopt_output("t1", &policy, path, "made.wav", Kind::Audio, "audio/wav", Some(job)).await
        }
    };
    let a = wav_bytes(100_000);
    let kept = upload(&f, "t1", &policy, "a.wav", &a).await.unwrap();
    agrees(&f.store, a.len() as u64);
    upload(&f, "t1", &policy, "a again.wav", &a).await.unwrap();
    agrees(&f.store, a.len() as u64);
    let made = output(a.clone(), "job_1").await.unwrap();
    assert_eq!(f.store.path_of(&made), f.store.path_of(&kept), "a job's output of the same bytes is the same copy");
    agrees(&f.store, a.len() as u64);
    upload(&f, "t2", &policy, "a.wav", &a).await.unwrap();
    agrees(&f.store, 2 * a.len() as u64);
    assert!(f.store.delete("t1", &kept.id).await);
    agrees(&f.store, 2 * a.len() as u64);
    f.store.delete_job_outputs("t1", "job_1").await;
    agrees(&f.store, a.len() as u64);
    // Past the store's limit (1 MiB) t2's oldest go; then it is full for t2.
    let b = upload(&f, "t2", &policy, "b.wav", &wav_bytes(200_000)).await.unwrap();
    agrees(&f.store, a.len() as u64 + b.bytes);
    let c = upload(&f, "t2", &policy, "c.wav", &wav_bytes(200_001)).await.unwrap();
    assert!(f.store.get("t2", &b.id).await.is_some(), "it fit");
    agrees(&f.store, a.len() as u64 + b.bytes + c.bytes);
    let d = upload(&f, "t2", &policy, "d.wav", &wav_bytes(200_002)).await.unwrap();
    assert!(f.store.get("t2", &b.id).await.is_none(), "pushed out");
    agrees(&f.store, c.bytes + d.bytes);
    // t3's one file is not room enough: it is pushed out in the transaction, which is given up.
    let s = upload(&f, "t3", &policy, "s.wav", &wav_bytes(50_000)).await.unwrap();
    let before = f.store.held().await;
    assert!(matches!(upload(&f, "t3", &policy, "e.wav", &wav_bytes(200_003)).await, Err(FileError::Full)));
    assert!(f.store.get("t3", &s.id).await.is_some());
    agrees(&f.store, before);
    f.store.age(&d.id).await;
    assert_eq!(f.store.sweep().await, 1);
    agrees(&f.store, before - d.bytes);
    // Opened again, what the copies hold is counted from the rows, whatever it was.
    f.store.db.with(|conn| Ok(conn.execute("UPDATE files_held SET bytes = 1", [])?)).unwrap();
    f.store.db.with(|conn| Ok(conn.execute("UPDATE blobs SET refs = 7", [])?)).unwrap();
    let again = FileStore::open(f.store.db.clone(), f.dir.join("files"), config).unwrap();
    agrees(&again, before - d.bytes);
}

/// When nothing of the holder's own frees the room the store's limit wants, the file is refused
/// and nothing was taken away: the rows that would have made room, and their copies, are as they
/// were and read back whole.
#[tokio::test]
async fn a_refusal_takes_nothing_away() {
    let config = FilesConfig { total_mb: 1, max_file_mb: 1, memo_mb: 1, ..FilesConfig::default() };
    let f = fixture_with(config);
    let policy = policy(10 << 20, 3600);
    let mine = upload(&f, "t1", &policy, "mine.wav", &wav_bytes(150_000)).await.unwrap();
    let theirs = upload(&f, "t2", &policy, "theirs.wav", &wav_bytes(200_000)).await.unwrap();
    let held = f.store.held().await;
    // Making room would take all of t1's and still not be enough.
    let refused = upload(&f, "t1", &policy, "big.wav", &wav_bytes(400_000)).await;
    assert!(matches!(refused, Err(FileError::Full)), "{refused:?}");
    assert_eq!(f.store.read(&f.store.get("t1", &mine.id).await.expect("its row"), 1 << 20).await.unwrap(), wav_bytes(150_000), "and its copy");
    assert_eq!(f.store.read(&theirs, 1 << 20).await.unwrap().len(), theirs.bytes as usize);
    assert_eq!((f.store.held().await, copies(&f), temp_files(&f)), (held, 2, 0));
}

/// A job's output is kept like an upload (its kind is the job's), with the
/// job's id, and goes with the job.
#[tokio::test]
async fn a_jobs_output_is_kept_and_goes_with_the_job() {
    let f = fixture();
    let policy = policy(1 << 20, 3600);
    let path = f.store.temp_path().unwrap();
    std::fs::write(&path, "X:1\nT:t\nK:C\nCDEF|\n").unwrap();
    let record = f.store.adopt_output("t1", &policy, path.clone(), "score.abc", Kind::Text, "text/vnd.abc", Some("job_1")).await.unwrap();
    assert!(!path.exists(), "the file moved into the store");
    assert_eq!((record.origin, record.kind, record.job_id.as_deref()), (Origin::Output, Kind::Text, Some("job_1")));
    assert_eq!(record.json()["purpose"], "output");
    // A second output with the same bytes is another file on the same copy.
    let path = f.store.temp_path().unwrap();
    std::fs::write(&path, "X:1\nT:t\nK:C\nCDEF|\n").unwrap();
    let second = f.store.adopt_output("t1", &policy, path, "again.abc", Kind::Text, "text/vnd.abc", Some("job_1")).await.unwrap();
    assert_ne!(second.id, record.id);
    assert_eq!(copies(&f), 1);
    // A holder without room for files has no outputs either.
    let path = f.store.temp_path().unwrap();
    std::fs::write(&path, "x").unwrap();
    assert!(matches!(f.store.adopt_output("t9", &super::Policy::default(), path.clone(), "x", Kind::Text, "text/plain", Some("job_2")).await, Err(FileError::NotAllowed)));
    f.store.delete_job_outputs("t2", "job_1").await;
    assert!(f.store.get("t1", &record.id).await.is_some(), "another holder's job id removes nothing");
    f.store.delete_job_outputs("t1", "job_1").await;
    assert!(f.store.get("t1", &record.id).await.is_none() && f.store.get("t1", &second.id).await.is_none());
    assert_eq!(copies(&f), 0);
}

/// What was made from a file's content is remembered for the holder, for as
/// long as his files are, and not for a holder who keeps no files.
#[tokio::test]
async fn what_was_made_from_a_content_is_remembered_for_its_holder() {
    let f = fixture();
    let policy = policy(1 << 20, 3600);
    let note = json!({"text": "こんにちは", "language": "ja"});
    assert!(f.store.memo_get("t1", "transcription", "abc:row").await.is_none());
    f.store.memo_put("t1", &policy, "transcription", "abc:row", &note).await;
    assert_eq!(f.store.memo_get("t1", "transcription", "abc:row").await, Some(note.clone()));
    assert!(f.store.memo_get("t2", "transcription", "abc:row").await.is_none(), "another holder's content is not one the first's note answers");
    assert!(f.store.memo_get("t1", "ocr", "abc:row").await.is_none(), "another kind of work");
    f.store.memo_put("t3", &super::Policy::default(), "transcription", "k", &note).await;
    assert!(f.store.memo_get("t3", "transcription", "k").await.is_none(), "no room for files, no notes");
    // A note too large to keep is not kept.
    f.store.memo_put("t1", &policy, "transcription", "huge", &json!({"text": "x".repeat(MEMO_MAX_BYTES)})).await;
    assert!(f.store.memo_get("t1", "transcription", "huge").await.is_none());
    // Its time runs out.
    let short = Policy::parse(r#"{"files_bytes": 1000, "files_ttl_seconds": 1}"#).unwrap();
    f.store.memo_put("t1", &short, "transcription", "short", &note).await;
    assert!(f.store.memo_get("t1", "transcription", "short").await.is_some());
    f.store.db.run(|db| db.with(|conn| Ok(conn.execute("UPDATE memos SET expires_at = 1", [])?))).await.unwrap();
    assert!(f.store.memo_get("t1", "transcription", "short").await.is_none());
    f.store.sweep().await;
    assert!(f.store.db.run(|db| db.with(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM memos", [], |row| row.get::<_, i64>(0))?))).await.unwrap() == 0);
}

/// Past the notes' limit the oldest are forgotten.
#[tokio::test]
async fn past_the_notes_limit_the_oldest_are_forgotten() {
    let f = fixture_with(FilesConfig { total_mb: 10, max_file_mb: 1, memo_mb: 1, ..FilesConfig::default() });
    let policy = policy(1 << 20, 3600);
    let big = |n: usize| json!({"text": "y".repeat(400 * 1024), "n": n});
    for n in 0..3 {
        f.store.memo_put("t1", &policy, "transcription", &format!("k{n}"), &big(n)).await;
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert!(f.store.memo_get("t1", "transcription", "k0").await.is_none(), "the oldest was forgotten");
    assert!(f.store.memo_get("t1", "transcription", "k1").await.is_some());
    assert!(f.store.memo_get("t1", "transcription", "k2").await.is_some());
}

/// A run that was killed leaves temporary files, copies no row holds and rows
/// whose copy is gone: the next start removes all three, keeps the copies that
/// are held, and counts what they hold again.
#[tokio::test]
async fn a_start_removes_what_a_killed_run_left() {
    let f = fixture();
    let policy = policy(1 << 20, 3600);
    let held = upload(&f, "t1", &policy, "a.png", &png_bytes(8, 8)).await.unwrap();
    let lost = upload(&f, "t1", &policy, "b.png", &png_bytes(9, 9)).await.unwrap();
    std::fs::remove_file(f.store.path_of(&lost)).unwrap();
    std::fs::write(f.store.temp_path().unwrap(), "half a file").unwrap();
    let stray = f.dir.join("files").join("blobs").join("ab");
    std::fs::create_dir_all(&stray).unwrap();
    std::fs::write(stray.join("ab0000"), "nobody holds this").unwrap();
    assert_eq!((temp_files(&f), copies(&f)), (1, 2));
    let again = FileStore::open(f.store.db.clone(), f.dir.join("files"), FilesConfig::default()).unwrap();
    assert_eq!((temp_files(&f), copies(&f)), (0, 1));
    assert_eq!(again.read(&held, 1 << 20).await.unwrap(), png_bytes(8, 8));
    assert!(again.get("t1", &lost.id).await.is_none(), "a row whose copy is gone");
    assert_eq!(again.held().await, held.bytes, "and it is not counted");
}

#[test]
fn a_name_is_shown_without_its_path_or_control_characters() {
    assert_eq!(clean_name("../../etc/passwd"), "passwd");
    assert_eq!(clean_name("C:\\Users\\me\\talk.wav"), "talk.wav");
    assert_eq!(clean_name("a\nb\u{7}.png"), "ab.png");
    assert_eq!(clean_name(""), "file");
    assert_eq!(clean_name(".."), "file");
    assert_eq!(clean_name("/"), "file");
    assert_eq!(clean_name(&"あ".repeat(500)).chars().count(), NAME_MAX_CHARS);
}
