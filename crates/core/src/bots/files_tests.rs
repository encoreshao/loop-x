use super::*;
use crate::bots::{Bot, BotDraft, DEFAULT_BUDGET_USD};
use chrono::Duration as Days;
use std::os::unix::fs::PermissionsExt;

struct Fx {
    dir: tempfile::TempDir,
    bots: Bots,
    bot: Bot,
    tools: Tools,
}

fn fx() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let bots = Bots {
        home: dir.path().join("home"),
        repo_root: dir.path().join("repo"),
    };
    let bot = create(&bots, "Mia");
    let tools = Tools::live();
    Fx {
        dir,
        bots,
        bot,
        tools,
    }
}

fn create(bots: &Bots, name: &str) -> Bot {
    let draft = BotDraft {
        name: name.into(),
        job: "Read".into(),
        tools: vec!["web.search".into()],
        budget_usd: DEFAULT_BUDGET_USD,
        office_id: None,
        color: None,
    };
    bots.create(&draft, Utc::now()).unwrap()
}

impl Fx {
    fn add(&self, name: &str, bytes: &[u8]) -> Result<File, String> {
        add(
            &self.bots,
            &self.bot.id,
            name,
            bytes,
            &self.tools,
            Utc::now(),
        )
    }
    /// Reads PDFs with a script instead.
    fn pdf_reader(&mut self, body: &str) {
        let path = self.dir.path().join("reader");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        self.tools.osascript = path;
    }
    fn folder(&self) -> PathBuf {
        dir(&self.bots, &self.bot.id)
    }
    fn on_disk(&self) -> Vec<String> {
        let entries = std::fs::read_dir(self.folder()).into_iter().flatten();
        let names = entries.map(|e| e.unwrap().file_name().into_string().unwrap());
        names.filter(|n| n != CONVERSATION).collect()
    }
}

#[test]
fn a_file_is_stored_and_read_in_parts() {
    let f = fx();
    let text = format!("{}{}", "a".repeat(PART_CHARS), "é");
    let file = f.add("notes.txt", text.as_bytes()).unwrap();
    assert_eq!(get(&f.bots, &f.bot.id, &file.id), Some(file.clone()));
    assert_eq!((file.name.as_str(), file.sent), ("notes.txt", false));
    assert_eq!(file.size, text.len() as u64);
    let read = |n| part(&f.bots, &f.bot.id, &file.id, n);
    assert_eq!(read(1), Ok(("a".repeat(PART_CHARS), 2)));
    assert_eq!(read(2), Ok(("é".into(), 2)));
    assert!(read(0).is_err() && read(3).is_err());
    let original = original(&f.bots, &f.bot.id, &file.id).unwrap();
    assert_eq!(std::fs::read(original).unwrap(), text.as_bytes());
    assert_eq!(image(&f.bots, &f.bot.id, &file.id), None);
}

#[test]
fn the_conversation_is_private_before_the_file_is_read() {
    let mut f = fx();
    let private = f.bots.output_dir(&f.bot.id).join("private");
    let seen = f.dir.path().join("seen");
    f.pdf_reader(&format!(
        "[ -f '{}' ] && touch '{}'",
        private.display(),
        seen.display()
    ));
    assert!(!conversation::is_private(&f.bots, &f.bot.id));
    assert!(f.add("a.pdf", b"%PDF-1.4").is_err());
    assert!(seen.exists());
    assert!(conversation::is_private(&f.bots, &f.bot.id));
    assert!(f.on_disk().is_empty(), "nothing is left of one that failed");
}

#[test]
fn limits_are_enforced() {
    let f = fx();
    let large = vec![b'a'; MAX_BYTES + 1];
    assert_eq!(f.add("a.txt", &large), Err(TOO_LARGE.into()));
    let ids: Vec<String> = (0..5)
        .map(|_| f.add("a.txt", &large[..MAX_BYTES]).unwrap().id)
        .collect();
    assert_eq!(f.add("a.txt", b"one more"), Err(FULL.into()));
    remove(&f.bots, &f.bot.id, &ids[0]).unwrap();
    let small: Vec<String> = (0..2)
        .map(|_| f.add("a.txt", b"small").unwrap().id)
        .collect();
    let six = [&ids[1..], &small[..]].concat();
    assert_eq!(six.len(), MAX_PER_MESSAGE + 1);
    assert_eq!(claim(&f.bots, &f.bot.id, &six), Err(TOO_MANY.into()));
    assert!(!get(&f.bots, &f.bot.id, &six[0]).unwrap().sent);
}

#[test]
fn a_name_with_a_path_or_html_is_only_a_name() {
    let f = fx();
    for (given, shown) in [
        ("../../etc/passwd", "passwd"),
        ("C:\\a\\b.txt", "b.txt"),
        ("<img src=x onerror=1>.txt", "<img src=x onerror=1>.txt"),
        ("a\u{202e}txt.exe\n", "atxt.exe"),
        ("..", "file"),
        ("", "file"),
    ] {
        let file = f.add(given, b"words").unwrap();
        assert_eq!(file.name, shown);
        assert!(f.folder().join(&file.id).join("original").is_file());
    }
    let long = f.add(&"n".repeat(500), b"words").unwrap();
    assert_eq!(long.name.chars().count(), MAX_NAME_CHARS);
    assert_eq!(f.on_disk().len(), 7);
}

#[test]
fn a_reset_during_a_conversion_leaves_no_file() {
    let mut f = fx();
    let (started, go) = (f.dir.path().join("started"), f.dir.path().join("go"));
    f.pdf_reader(&format!(
        "touch '{}'; while [ ! -f '{}' ]; do sleep 0.02; done; echo text > \"$6\"; echo OK",
        started.display(),
        go.display()
    ));
    std::thread::scope(|s| {
        let adding = s.spawn(|| f.add("a.pdf", b"%PDF-1.4"));
        while !started.exists() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        conversation::reset(&f.bots, &f.bot.id).unwrap();
        // The new conversation has a file of its own.
        let mine = f.add("b.txt", b"mine").unwrap();
        std::fs::write(&go, "").unwrap();
        assert_eq!(adding.join().unwrap(), Err(NEW_CONVERSATION.into()));
        assert_eq!(f.on_disk(), [mine.id]);
    });
}

#[test]
fn another_bots_file_and_a_path_are_not_found() {
    let f = fx();
    let file = f.add("a.txt", b"words").unwrap();
    let rex = create(&f.bots, "Rex");
    let path = format!("../../{}/files/{}", f.bot.id, file.id);
    for id in [file.id.as_str(), &path, "", "..", CONVERSATION] {
        assert_eq!(get(&f.bots, &rex.id, id), None, "{id}");
        assert_eq!(original(&f.bots, &rex.id, id), None, "{id}");
        assert!(part(&f.bots, &rex.id, id, 1).is_err(), "{id}");
        assert!(remove(&f.bots, &rex.id, id).is_err(), "{id}");
        assert!(claim(&f.bots, &rex.id, &[id.into()]).is_err(), "{id}");
    }
    assert!(get(&f.bots, &f.bot.id, &file.id).is_some());
}

#[test]
fn a_reset_removes_the_files() {
    let f = fx();
    let file = f.add("a.txt", b"words").unwrap();
    claim(&f.bots, &f.bot.id, &[file.id]).unwrap();
    conversation::reset(&f.bots, &f.bot.id).unwrap();
    assert!(!f.folder().exists());
    let left = std::fs::read_dir(f.bots.output_dir(&f.bot.id)).unwrap();
    let left: Vec<_> = left.map(|e| e.unwrap().file_name()).collect();
    assert!(
        !left.iter().any(|n| n.to_string_lossy().contains("files")),
        "{left:?}"
    );
}

#[test]
fn a_file_never_sent_goes_after_a_day() {
    let f = fx();
    let (kept, dropped) = (f.add("a.txt", b"a").unwrap(), f.add("b.txt", b"b").unwrap());
    claim(&f.bots, &f.bot.id, std::slice::from_ref(&kept.id)).unwrap();
    let hours = |n| Utc::now() + Days::hours(n);
    prune(&f.bots, &f.bot.id, hours(23));
    assert!(get(&f.bots, &f.bot.id, &dropped.id).is_some());
    prune(&f.bots, &f.bot.id, hours(25));
    assert_eq!(f.on_disk(), [kept.id]);
}

#[test]
fn folders_and_files_are_private_to_the_user() {
    let f = fx();
    let file = f.add("a.txt", b"words").unwrap();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let folder = f.folder().join(&file.id);
    assert_eq!((mode(&f.folder()), mode(&folder)), (0o700, 0o700));
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        assert_eq!(mode(&path), 0o600, "{path:?}");
    }
}

#[test]
fn claiming_twice_is_refused() {
    let f = fx();
    let id = f.add("a.txt", b"words").unwrap().id;
    let twice = [id.clone(), id.clone()];
    assert_eq!(claim(&f.bots, &f.bot.id, &twice), Err(SENT.into()));
    let files = claim(&f.bots, &f.bot.id, std::slice::from_ref(&id)).unwrap();
    assert!(files[0].sent);
    assert_eq!(
        claim(&f.bots, &f.bot.id, std::slice::from_ref(&id)),
        Err(SENT.into())
    );
    assert_eq!(remove(&f.bots, &f.bot.id, &id), Err(SENT.into()));
}
