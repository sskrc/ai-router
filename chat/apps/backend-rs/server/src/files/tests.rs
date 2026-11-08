//! The store: whose a file is, the rooms, the same content, what runs out, and
//! what a crash leaves.

use super::*;

/// A store over a data directory of its own, with `[files]` as `files` says.
fn store(files: &str) -> (Files, PathBuf) {
    let dir = crate::db::test_dir();
    let config = crate::config::Config::parse(&format!("[server]\nlisten = \"127.0.0.1:0\"\ndata_dir = \"{}\"\n[files]\n{files}", dir.display())).unwrap();
    (Files::open(Db::open_in_memory(), config.files).unwrap(), dir)
}

fn holder(token: &str, user: Option<&str>, room: u64) -> Holder {
    Holder { token: token.into(), key: holder_of(token, user), room, token_room: room, ttl_ms: 60_000 }
}

async fn upload(files: &Files, holder: &Holder, name: &str, bytes: &[u8]) -> std::result::Result<FileRecord, FileError> {
    let hold = files.begin(holder)?;
    let mut spool = files.receive(holder, hold).await?;
    spool.write(bytes).await?;
    files.commit_upload(holder, spool.finish().await?, name).await
}

/// The same content of one holder is one copy and counts once in the room,
/// whatever it is called; each upload is a file of its own name.
#[tokio::test]
async fn the_same_content_of_one_holder_is_kept_once() {
    let (files, dir) = store("");
    let alice = holder("t1", Some("alice"), 10);
    let first = upload(&files, &alice, "a.csv", b"1,2\n3,4\n").await.unwrap();
    let again = upload(&files, &alice, "b.csv", b"1,2\n3,4\n").await.unwrap();
    assert_ne!(first.id, again.id);
    assert_eq!((first.name.as_str(), again.name.as_str(), again.mime.as_str(), again.kind), ("a.csv", "b.csv", "text/csv", Kind::Text));
    assert_eq!((files.copies(), files.held()), (1, 8));
    let made = files.put(&alice, None, b"1,2\n3,4\n", "made.csv", "text/csv", Kind::Text).await.unwrap();
    assert_eq!((files.copies(), made.origin), (1, Origin::Output), "a tool's file of the same bytes is the same copy");
    assert!(matches!(upload(&files, &alice, "c.txt", b"xyz").await, Err(FileError::Full)), "8 bytes held of 10");
    assert!(files.delete(&alice.key, &first.id).await);
    assert_eq!(files.read(&alice.key, &again.id, 100).await.unwrap().1, b"1,2\n3,4\n", "the copy stays while a row holds it");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Two holders' same content is two copies: neither the room, the store's limit
/// nor what is left after one deletes says anything of the other's; neither reads,
/// lists or removes the other's file, by the same answer as an id that never was.
#[tokio::test]
async fn a_holder_learns_nothing_of_anothers_files() {
    let (files, dir) = store("");
    let (alice, bob, app) = (holder("t1", Some("alice"), 100), holder("t1", Some("bob"), 100), holder("t1", None, 100));
    let hers = upload(&files, &alice, "secret.txt", b"the same words").await.unwrap();
    let his = upload(&files, &bob, "mine.txt", b"the same words").await.unwrap();
    assert_eq!(hers.sha256, his.sha256);
    assert_eq!(files.copies(), 2, "one copy for each holder");
    assert_ne!(files.path_of(&hers), files.path_of(&his));
    for other in [&bob, &app] {
        assert!(files.get(&other.key, &hers.id).await.is_none());
        assert!(matches!(files.read(&other.key, &hers.id, 100).await, Err(FileError::NotFound)));
        assert!(!files.delete(&other.key, &hers.id).await);
        assert!(!files.list(&other.key, 10).await.0.iter().any(|file| file.id == hers.id));
    }
    assert!(files.delete(&bob.key, &his.id).await);
    assert_eq!(files.read(&alice.key, &hers.id, 100).await.unwrap().1, b"the same words", "her copy is her own");
    assert!(!files.path_of(&his).exists(), "his copy went with his row");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A token's room is every holder of it together: naming another end user makes
/// no more room. And a token keeps no more files than `files_per_token`.
#[tokio::test]
async fn naming_end_users_makes_no_more_room() {
    let (files, dir) = store("files_per_token = 3\n");
    let alice = holder("t1", Some("alice"), 10);
    upload(&files, &alice, "a", b"123456").await.unwrap();
    assert!(matches!(upload(&files, &holder("t1", Some("bob"), 10), "b", b"12345").await, Err(FileError::Full)), "6 of the token's 10 are taken");
    upload(&files, &holder("t2", Some("bob"), 10), "b", b"12345").await.expect("another token's room");
    upload(&files, &alice, "a2", b"123456").await.expect("the same content takes no room");
    upload(&files, &alice, "a3", b"123456").await.expect("the third file");
    assert!(matches!(upload(&files, &holder("t1", Some("carol"), 10), "c", b"1").await, Err(FileError::Full)), "the token's count");
    assert!(matches!(files.begin(&holder("t1", None, 0)), Err(FileError::NotAllowed)), "no room is none");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A spool of the holder's, its place taken.
async fn spool(files: &Files, holder: &Holder) -> std::result::Result<Spool, FileError> {
    let hold = files.begin(holder)?;
    files.receive(holder, hold).await
}

/// An upload is ended by the byte that passes one file's limit or the holder's
/// room, whatever it said its length was; and a token has no more uploads coming
/// in at once than `uploads_per_token`, its place taken before anything comes.
#[tokio::test]
async fn an_upload_ends_at_the_byte_past_its_limit() {
    let (files, dir) = store("max_file_mb = 1\nuploads_per_token = 2\n");
    let big = holder("t1", None, 10 << 20);
    let mut spool1 = spool(&files, &big).await.unwrap();
    spool1.write(&vec![0u8; 1 << 20]).await.unwrap();
    assert!(matches!(spool1.write(b"x").await, Err(FileError::TooLarge)));
    drop(spool1);
    let small = holder("t2", None, 4);
    let mut spool2 = spool(&files, &small).await.unwrap();
    assert!(matches!(spool2.write(b"12345").await, Err(FileError::Full)));
    drop(spool2);
    let (one, two) = (files.begin(&big).unwrap(), files.begin(&big).unwrap());
    assert!(matches!(files.begin(&big), Err(FileError::Busy)), "the places are taken before anything comes");
    assert!(files.begin(&small).is_ok(), "another token's own count");
    drop((one, two));
    assert!(spool(&files, &big).await.is_ok(), "one that went makes room");
    assert_eq!(std::fs::read_dir(files.root().join("tmp")).unwrap().count(), 0, "what was dropped is removed");
    std::fs::remove_dir_all(dir).unwrap();
}

/// One token's uploads coming in hold no more than its own room together, so it
/// cannot take the room of every other's; the room in all is held besides; what
/// an upload held is given back when it goes.
#[tokio::test]
async fn one_tokens_uploads_hold_no_more_than_its_room() {
    let (files, dir) = store("spool_mb = 3\n");
    let mb = 1 << 20;
    let greedy = holder("t1", None, 2 * mb);
    let (mut one, mut two) = (spool(&files, &greedy).await.unwrap(), spool(&files, &greedy).await.unwrap());
    one.write(&vec![1u8; mb as usize]).await.unwrap();
    two.write(&vec![2u8; mb as usize]).await.unwrap();
    assert!(matches!(one.write(b"x").await, Err(FileError::Busy)), "the token's room, together");
    let other = holder("t2", None, 4 * mb);
    let mut theirs = spool(&files, &other).await.unwrap();
    theirs.write(&vec![3u8; mb as usize]).await.expect("another token's upload is not held up by the first's");
    assert!(matches!(theirs.write(b"y").await, Err(FileError::Busy)), "the room in all (3 MiB)");
    drop((one, two));
    let mut again = spool(&files, &other).await.unwrap();
    again.write(&vec![4u8; mb as usize]).await.expect("what the first held was given back");
    std::fs::remove_dir_all(dir).unwrap();
}

/// What the copies hold in all is kept with them and is what the rows hold, a
/// copy once, after a file is kept, a copy is shared, a file is written again,
/// deleted, swept and pushed out by the store's limit, and when the store opens.
#[tokio::test]
async fn what_the_copies_hold_is_kept_with_them() {
    let dir = crate::db::test_dir();
    let config = crate::config::Config::parse(&format!("[server]\nlisten = \"127.0.0.1:0\"\ndata_dir = \"{}\"\n[files]\ntotal_mb = 1\n", dir.display())).unwrap();
    let db = Db::open_in_memory();
    let files = Files::open(db.clone(), config.files.clone()).unwrap();
    let agrees = |files: &Files, held: u64| {
        let recount = files.recounted();
        assert_eq!((recount.counted, recount.held), (held, held), "the rows hold {}, the store says {}", recount.counted, recount.held);
        assert_eq!(recount.rows, recount.refs, "each copy's count of rows");
    };
    let (alice, bob) = (holder("t1", None, 4 << 20), holder("t2", None, 4 << 20));
    let a = files.put(&alice, None, &vec![1u8; 300 << 10], "a", "application/octet-stream", Kind::Document).await.unwrap();
    agrees(&files, 300 << 10);
    let same = upload(&files, &alice, "a again", &vec![1u8; 300 << 10]).await.unwrap();
    agrees(&files, 300 << 10);
    files.put(&bob, None, &vec![1u8; 300 << 10], "b", "application/octet-stream", Kind::Document).await.unwrap();
    agrees(&files, 600 << 10);
    let id = "3f0c8a1e-2b4d-4c6e-8f00-112233445566";
    files.put(&alice, Some(id), b"first", "x", "text/plain", Kind::Text).await.unwrap();
    files.put(&alice, Some(id), b"second!", "x", "text/plain", Kind::Text).await.unwrap();
    agrees(&files, (600 << 10) + 7);
    assert!(files.delete(&alice.key, &same.id).await);
    agrees(&files, (600 << 10) + 7);
    // Past the store's limit (1 MiB) her oldest go; then it is full for her.
    files.put(&alice, None, &vec![2u8; 500 << 10], "big", "application/octet-stream", Kind::Document).await.unwrap();
    assert!(files.get_now(&alice.key, &a.id).is_none(), "her oldest went");
    agrees(&files, (800 << 10) + 7);
    assert!(matches!(files.put(&alice, None, &vec![3u8; 900 << 10], "too big", "application/octet-stream", Kind::Document).await, Err(FileError::Full)));
    agrees(&files, (800 << 10) + 7);
    files.age(id);
    assert_eq!(files.sweep().await, 1);
    agrees(&files, 800 << 10);
    db.with(|conn| Ok(conn.execute("UPDATE files_held SET bytes = 1", [])?)).unwrap();
    let files = Files::open(db, config.files).unwrap();
    agrees(&files, 800 << 10);
    std::fs::remove_dir_all(dir).unwrap();
}

/// The directory `[files] dir` names is the store's own: one that has things in
/// it and no mark of the store (a directory of the operator's, named by
/// mistake) is not touched, and the store does not open.
#[tokio::test]
async fn a_directory_that_is_not_a_store_is_not_touched() {
    use std::os::unix::fs::PermissionsExt;
    let dir = crate::db::test_dir();
    let home = dir.join("home");
    std::fs::create_dir_all(home.join("tmp")).unwrap();
    std::fs::write(home.join("tmp").join("notes.txt"), b"mine").unwrap();
    std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o755)).unwrap();
    let config = |place: &Path| crate::config::Config::parse(&format!("[server]\nlisten = \"127.0.0.1:0\"\ndata_dir = \"{}\"\n[files]\ndir = \"{}\"\n", dir.display(), place.display())).unwrap().files;
    let error = Files::open(Db::open_in_memory(), config(&home)).err().expect("not a store").to_string();
    assert!(error.contains(MARKER), "{error}");
    assert_eq!(std::fs::read(home.join("tmp").join("notes.txt")).unwrap(), b"mine", "nothing of it was removed");
    assert_eq!(std::fs::metadata(&home).unwrap().permissions().mode() & 0o777, 0o755, "nor narrowed");
    let empty = dir.join("empty");
    std::fs::create_dir(&empty).unwrap();
    Files::open(Db::open_in_memory(), config(&empty)).expect("an empty directory becomes a store");
    assert!(empty.join(MARKER).is_file());
    Files::open(Db::open_in_memory(), config(&empty)).expect("and opens again as one");
    std::fs::remove_dir_all(dir).unwrap();
}

/// An end user's room is the policy's for one user, within the token's; the
/// token's own is the token's. A time too long to count is no time at all.
#[test]
fn an_end_users_room_is_the_policys_for_one_user() {
    let token = |policy: &str| TokenRecord { id: "t1".into(), name: "app".into(), policy: crate::policy::Policy::parse(policy).unwrap(), router_token: None, created_at: 0, revoked_at: None, short: None };
    let of = |token: &TokenRecord, user: Option<&str>| Holder::of(token, user).unwrap();
    let shared = token(r#"{"files_bytes": 1000, "files_bytes_per_user": 100}"#);
    assert_eq!((of(&shared, Some("alice")).room, of(&shared, Some("alice")).token_room), (100, 1000));
    assert_eq!(of(&shared, None).room, 1000, "the token's own");
    assert_eq!(of(&token(r#"{"files_bytes": 1000}"#), Some("alice")).room, 1000, "not written: the token's");
    assert_eq!(of(&token(r#"{"files_bytes": 1000, "files_ttl_seconds": 18446744073709551615}"#), None).ttl_ms, i64::MAX);
}

/// An end user keeps no more than the policy's room for one user, though the
/// token has more.
#[tokio::test]
async fn an_end_user_keeps_no_more_than_their_room() {
    let (files, dir) = store("");
    let alice = Holder { room: 10, ..holder("t1", Some("alice"), 100) };
    upload(&files, &alice, "a", b"123456789").await.unwrap();
    assert!(matches!(upload(&files, &alice, "b", b"12").await, Err(FileError::Full)));
    upload(&files, &holder("t1", Some("bob"), 100), "b", b"12").await.expect("another user's room");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Past the whole store's limit a holder's own oldest file goes, never another
/// holder's; when nothing of its own frees the room, it is refused and nothing
/// was taken away (the rows and their copies are as they were).
#[tokio::test]
async fn past_the_stores_limit_only_the_holders_own_files_go() {
    let (files, dir) = store("total_mb = 1\n");
    let mb = 1 << 20;
    let (alice, bob) = (holder("t1", None, 10 * mb), holder("t2", None, 10 * mb));
    let old = files.put(&alice, None, &vec![1u8; 400 << 10], "old", "application/octet-stream", Kind::Document).await.unwrap();
    let bobs = files.put(&bob, None, &vec![2u8; 400 << 10], "bob", "application/octet-stream", Kind::Document).await.unwrap();
    let new = files.put(&alice, None, &vec![3u8; 400 << 10], "new", "application/octet-stream", Kind::Document).await.unwrap();
    assert!(files.get(&alice.key, &old.id).await.is_none(), "her oldest went");
    assert!(files.get(&bob.key, &bobs.id).await.is_some(), "his did not");
    assert!(matches!(files.put(&bob, None, &vec![4u8; 700 << 10], "big", "application/octet-stream", Kind::Document).await, Err(FileError::Full)));
    assert_eq!(files.read(&bob.key, &bobs.id, mb).await.unwrap().1.len(), 400 << 10, "his file is whole: a refusal takes nothing away");
    assert_eq!(files.read(&alice.key, &new.id, mb).await.unwrap().1.len(), 400 << 10);
    assert_eq!(files.copies(), 2);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A file that ran out is not read, listed or removed by anyone, and the sweep
/// takes its row and its copy away.
#[tokio::test]
async fn what_ran_out_is_read_by_nobody_and_swept() {
    let (files, dir) = store("");
    let alice = holder("t1", None, 100);
    for at in 0..3 {
        files.put(&alice, None, format!("file {at}").as_bytes(), "x.txt", "text/plain", Kind::Text).await.unwrap();
    }
    assert!(files.list(&alice.key, 2).await.1, "more than were listed");
    assert!(!files.list(&alice.key, 3).await.1);
    let gone = files.put(&alice, None, b"old", "old.txt", "text/plain", Kind::Text).await.unwrap();
    let kept = files.put(&alice, None, b"new", "new.txt", "text/plain", Kind::Text).await.unwrap();
    files.age(&gone.id);
    assert!(files.get(&alice.key, &gone.id).await.is_none() && files.get_now(&alice.key, &gone.id).is_none());
    assert_eq!(files.list(&alice.key, 10).await.0.len(), 4);
    assert!(!files.delete(&alice.key, &gone.id).await);
    assert_eq!(files.sweep().await, 1);
    assert!(!files.path_of(&gone).exists() && files.path_of(&kept).exists());
    assert_eq!(files.sweep().await, 0);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A tool's file keeps the id it was given; the holder's own is written again,
/// another holder's id is not taken, and an id that is not one is refused. What
/// a tool says of it after its bytes is kept, held to a name and a type.
#[tokio::test]
async fn a_tools_id_is_its_own() {
    let (files, dir) = store("");
    let (alice, bob) = (holder("t1", Some("alice"), 100), holder("t1", Some("bob"), 100));
    let id = "3f0c8a1e-2b4d-4c6e-8f00-112233445566";
    files.put(&alice, Some(id), b"first", id, "application/octet-stream", Kind::Document).await.unwrap();
    let again = files.put(&alice, Some(id), b"second!", "x", "text/plain", Kind::Text).await.unwrap();
    assert_eq!((again.id.as_str(), again.bytes), (id, 7));
    assert_eq!(files.copies(), 1, "the first bytes went with the row they were");
    assert!(matches!(files.put(&bob, Some(id), b"over", "x", "text/plain", Kind::Text).await, Err(FileError::Taken)));
    for bad in ["", "../x", "a b", &"a".repeat(65)] {
        assert!(matches!(files.put(&alice, Some(bad), b"x", "x", "text/plain", Kind::Text).await, Err(FileError::Taken)), "{bad:?}");
    }
    assert!(files.describe(&alice.key, id, "../../etc/\u{202E}gnp.exe", "Text/HTML; charset=x", Kind::Text));
    let described = files.get_now(&alice.key, id).unwrap();
    assert_eq!((described.name.as_str(), described.mime.as_str()), ("gnp.exe", "application/octet-stream"));
    assert!(!files.describe(&bob.key, id, "x", "text/plain", Kind::Text), "another holder's is not described");
    assert_eq!(files.read(&alice.key, id, 7).await.unwrap().1, b"second!");
    assert!(matches!(files.read(&alice.key, id, 6).await, Err(FileError::TooLarge)));
    std::fs::remove_dir_all(dir).unwrap();
}

/// What a crash leaves is mended when the store opens again: the temporary
/// files, a copy no row holds and a row whose copy is gone are removed, and the
/// places are the server's user's alone.
#[tokio::test]
async fn the_store_mends_what_a_crash_left_when_it_opens() {
    use std::os::unix::fs::PermissionsExt;
    let dir = crate::db::test_dir();
    let config = crate::config::Config::parse(&format!("[server]\nlisten = \"127.0.0.1:0\"\ndata_dir = \"{}\"\n", dir.display())).unwrap();
    let db = Db::open_in_memory();
    let files = Files::open(db.clone(), config.files.clone()).unwrap();
    let alice = holder("t1", None, 100);
    let kept = files.put(&alice, None, b"kept", "kept", "text/plain", Kind::Text).await.unwrap();
    let lost = files.put(&alice, None, b"lost", "lost", "text/plain", Kind::Text).await.unwrap();
    std::fs::remove_file(files.path_of(&lost)).unwrap();
    let stray = files.blob_path(&blob_of("t9", "abc"));
    std::fs::create_dir_all(stray.parent().unwrap()).unwrap();
    std::fs::write(&stray, b"stray").unwrap();
    std::fs::write(files.root().join("tmp").join("half"), b"half").unwrap();
    std::fs::set_permissions(files.path_of(&kept), std::fs::Permissions::from_mode(0o644)).unwrap();
    std::fs::set_permissions(files.root(), std::fs::Permissions::from_mode(0o755)).unwrap();

    let files = Files::open(db, config.files).unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    assert!(files.get_now(&alice.key, &kept.id).is_some());
    assert!(files.get_now(&alice.key, &lost.id).is_none(), "a row whose copy is gone");
    assert!(!stray.exists(), "a copy no row holds");
    assert_eq!(std::fs::read_dir(files.root().join("tmp")).unwrap().count(), 0);
    assert_eq!((mode(files.root()), mode(&files.root().join("blobs")), mode(&files.path_of(&kept))), (0o700, 0o700, 0o600));
    std::fs::remove_dir_all(dir).unwrap();
}

/// What a caller called a file is a name to show: never a path, a control
/// character or a mark that turns the text's direction.
#[test]
fn a_name_is_a_name_and_never_a_path() {
    assert_eq!(clean_name("../../etc/passwd"), "passwd");
    assert_eq!(clean_name("C:\\Users\\x\\report.pdf"), "report.pdf");
    assert_eq!(clean_name("a\u{0}b\nc.txt"), "abc.txt");
    assert_eq!(clean_name("photo\u{202E}gnp.exe"), "photognp.exe");
    assert_eq!(clean_name("a\u{2028}b\u{2029}c"), "abc", "the separators of lines and paragraphs");
    for nothing in ["", "..", ".", "dir/", "\u{200F}"] {
        assert_eq!(clean_name(nothing), "file", "{nothing:?}");
    }
    assert_eq!(clean_name(&"あ".repeat(300)).chars().count(), NAME_MAX_CHARS);
    assert!(new_id().starts_with("file_") && new_id().len() == 37 && new_id() != new_id());
}
