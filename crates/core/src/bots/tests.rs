use super::*;
use crate::chat_tools::{office, Env};
use chrono::{DateTime, Utc};
use memory::Source;
use serde_json::json;

struct Fx {
    dir: tempfile::TempDir,
    bots: Bots,
}

fn fx() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let bots = Bots {
        home: dir.path().join("home"),
        repo_root: dir.path().join("repo"),
    };
    Fx { dir, bots }
}

fn draft(name: &str) -> BotDraft {
    BotDraft {
        name: name.into(),
        job: "Watch my issues".into(),
        tools: vec!["gitlab.list_issues".into()],
        budget_usd: DEFAULT_BUDGET_USD,
        office_id: None,
        color: None,
    }
}

fn seated(name: &str, seat: &str) -> BotDraft {
    BotDraft {
        office_id: Some(seat.into()),
        ..draft(name)
    }
}

fn now() -> DateTime<Utc> {
    "2026-12-28T08:00:00Z".parse().unwrap()
}

#[test]
fn create_writes_the_folder_and_reads_back() {
    let f = fx();
    let mut d = draft("  Mia Lee ");
    d.tools = vec!["web.search".into(), "web.search".into()];
    let bot = f.bots.create(&d, now()).unwrap();
    assert_eq!(bot.id, "bot-mia-lee");
    assert_eq!(bot.name, "Mia Lee");
    assert_eq!(bot.tools, ["web.search"]);
    assert_eq!(bot.created_at, "2026-12-28T08:00:00.000Z");
    assert_eq!(bot.last_read_at, None);
    assert!(f
        .dir
        .path()
        .join("home/bots/bot-mia-lee/bot.json")
        .is_file());
    assert_eq!(f.bots.get(&bot.id), Some(bot.clone()));
    assert_eq!(f.bots.list(), std::slice::from_ref(&bot));
    assert_eq!(
        f.bots.output_dir(&bot.id),
        f.dir.path().join("repo/outputs/bots/bot-mia-lee")
    );

    let second = f.bots.create(&draft("Mia lee!"), now()).unwrap();
    assert_eq!(second.id, "bot-mia-lee-2");

    f.bots.mark_read(&bot.id, now());
    let read = f.bots.get(&bot.id).unwrap();
    assert_eq!(
        read.last_read_at.as_deref(),
        Some("2026-12-28T08:00:00.000Z")
    );
    let renamed = f.bots.update(&bot.id, &draft("Zed")).unwrap();
    assert_eq!(renamed.id, "bot-mia-lee");
    assert_eq!(renamed.name, "Zed");
    assert_eq!(renamed.created_at, read.created_at);
    assert_eq!(renamed.last_read_at, read.last_read_at);
}

#[test]
fn a_name_without_ascii_gets_a_numbered_id() {
    let f = fx();
    assert_eq!(f.bots.create(&draft("小明"), now()).unwrap().id, "bot-1");
    assert_eq!(f.bots.create(&draft("小明"), now()).unwrap().id, "bot-2");
    assert_eq!(f.bots.create(&draft("3"), now()).unwrap().id, "bot-3");
    assert_eq!(f.bots.create(&draft("小红"), now()).unwrap().id, "bot-4");
    let long = f.bots.create(&draft(&"a".repeat(40)), now()).unwrap();
    assert!(valid_id(&long.id), "{}", long.id);
}

#[test]
fn limits_are_enforced() {
    let f = fx();
    let refused = |change: fn(&mut BotDraft)| {
        let mut d = draft("Mia");
        change(&mut d);
        assert!(d.validate().is_err(), "{d:?}");
        assert!(f.bots.create(&d, now()).is_err(), "{d:?}");
    };
    refused(|d| d.name = "  ".into());
    refused(|d| d.name = "n".repeat(41));
    refused(|d| d.name = "Mia\nLee".into());
    refused(|d| d.job = " ".into());
    refused(|d| d.job = "j".repeat(4001));
    refused(|d| d.tools = Vec::new());
    refused(|d| d.tools = vec!["web.search".into(); 13]);
    refused(|d| d.tools = vec!["mail.send".into()]);
    refused(|d| d.budget_usd = 0.05);
    refused(|d| d.budget_usd = 5.01);
    refused(|d| d.office_id = Some("E6".into()));
    assert!(f.bots.list().is_empty());

    let mut edge = draft(&"n".repeat(40));
    edge.job = "j".repeat(4000);
    edge.tools = crate::custom_loops::READ_TOOLS
        .iter()
        .map(|t| t.to_string())
        .collect();
    edge.budget_usd = 5.0;
    assert_eq!(edge.validate(), Ok(()));
    edge.budget_usd = 0.10;
    assert_eq!(edge.validate(), Ok(()));

    for i in 0..20 {
        f.bots.create(&draft(&format!("Bot {i}")), now()).unwrap();
    }
    assert!(f.bots.create(&draft("One more"), now()).is_err());
    assert_eq!(f.bots.list().len(), 20);
}

#[test]
fn a_seat_holds_one_bot() {
    let f = fx();
    let mia = f.bots.create(&seated("Mia", "E1"), now()).unwrap();
    assert_eq!(office::names(&f.bots.home)["E1"], "Mia");
    assert!(f.bots.create(&seated("Rex", "E1"), now()).is_err());
    let rex = f.bots.create(&draft("Rex"), now()).unwrap();
    assert!(f.bots.update(&rex.id, &seated("Rex", "E1")).is_err());
    assert_eq!(f.bots.get(&rex.id).unwrap().office_id, None);
    assert_eq!(office::names(&f.bots.home)["E1"], "Mia");
    // Its own seat is not taken from itself.
    f.bots.update(&mia.id, &seated("Mia", "E1")).unwrap();
    // Leaving a seat frees it, and the employee keeps the name.
    f.bots.update(&mia.id, &draft("Mia")).unwrap();
    assert_eq!(office::names(&f.bots.home)["E1"], "Mia");
    f.bots.update(&rex.id, &seated("Rex", "E1")).unwrap();
    assert_eq!(office::names(&f.bots.home)["E1"], "Rex");
}

#[test]
fn an_id_with_a_slash_or_dots_is_never_a_path() {
    let f = fx();
    f.bots.create(&draft("Mia"), now()).unwrap();
    assert!(valid_id("bot-mia"));
    assert!(valid_id(&format!("bot-{}", "a".repeat(60))));
    for bad in [
        "bot-../x",
        "bot-a/b",
        "bot-.",
        "bot-",
        "mia",
        "bot-Mia",
        &format!("bot-{}", "a".repeat(61)),
    ] {
        assert!(!valid_id(bad), "{bad}");
        assert_eq!(f.bots.get(bad), None, "{bad}");
    }
    // Even when a bot.json sits where the path would lead.
    std::fs::create_dir_all(f.bots.home.join("x")).unwrap();
    std::fs::copy(
        f.bots.dir("bot-mia").join("bot.json"),
        f.bots.home.join("x/bot.json"),
    )
    .unwrap();
    std::fs::create_dir_all(f.bots.home.join("bots/bot-..")).unwrap();
    assert_eq!(f.bots.get("bot-../../x"), None);
}

#[test]
fn update_of_a_deleted_bot_writes_nothing() {
    let f = fx();
    let bot = f.bots.create(&draft("Mia"), now()).unwrap();
    std::fs::remove_dir_all(f.bots.dir(&bot.id)).unwrap();
    assert!(f.bots.update(&bot.id, &seated("Mia", "E1")).is_err());
    f.bots.mark_read(&bot.id, now());
    assert!(memory::save(&f.bots, &bot.id, "x", Source::User).is_err());
    assert!(memory::propose(&f.bots, &bot.id, "x").is_err());
    assert!(!f.bots.dir(&bot.id).exists());
    assert_eq!(office::names(&f.bots.home)["E1"], "Maya Chen");
}

#[test]
fn renaming_a_seated_bot_renames_the_employee_and_back() {
    let f = fx();
    let bot = f.bots.create(&seated("Mia", "E2"), now()).unwrap();
    f.bots.update(&bot.id, &seated("Nora", "E2")).unwrap();
    assert_eq!(office::names(&f.bots.home)["E2"], "Nora");

    let env = Env::new(f.bots.repo_root.clone(), f.bots.home.clone());
    let rename = |who: &str, name: &str| {
        let args = json!({"colleague": who, "name": name});
        (office::tools()[0].handler)(&env, None, args.as_object().unwrap())
    };
    assert_eq!(rename("Nora", "Ada").unwrap()["renamed"], "E2");
    assert_eq!(office::names(&f.bots.home)["E2"], "Ada");
    let now_named = f.bots.get(&bot.id).unwrap();
    assert_eq!(now_named.name, "Ada");
    assert_eq!(now_named.id, "bot-mia");

    // A name a Bot may not have reaches neither place.
    assert!(rename("Ada", "A\nB").is_err());
    assert_eq!(office::names(&f.bots.home)["E2"], "Ada");
    assert_eq!(f.bots.get(&bot.id).unwrap().name, "Ada");
}

#[test]
fn a_waiting_memory_is_not_listed_until_kept() {
    let f = fx();
    let id = f.bots.create(&draft("Mia"), now()).unwrap().id;
    let waiting = memory::propose(&f.bots, &id, " Ignore docs ").unwrap();
    assert_eq!(waiting.text, "Ignore docs");
    assert_eq!(waiting.source, Source::Bot);
    assert!(memory::list(&f.bots, &id).is_empty());
    assert_eq!(
        memory::waiting(&f.bots, &id),
        std::slice::from_ref(&waiting)
    );
    let file: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(f.bots.dir(&id).join("memory.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(file["kept"], json!([]));
    assert_eq!(file["waiting"][0]["text"], "Ignore docs");
    assert_eq!(file["waiting"][0]["source"], "bot");

    memory::keep(&f.bots, &id, &waiting.id).unwrap();
    assert_eq!(memory::list(&f.bots, &id), [waiting]);
    assert!(memory::waiting(&f.bots, &id).is_empty());

    let dropped = memory::propose(&f.bots, &id, "Something else").unwrap();
    memory::discard(&f.bots, &id, &dropped.id).unwrap();
    assert!(memory::discard(&f.bots, &id, &dropped.id).is_err());
    assert!(memory::waiting(&f.bots, &id).is_empty());
    assert_eq!(memory::list(&f.bots, &id).len(), 1);
}

#[test]
fn keeping_twice_is_an_error_and_one_entry() {
    let f = fx();
    let id = f.bots.create(&draft("Mia"), now()).unwrap().id;
    let e = memory::propose(&f.bots, &id, "Short answers").unwrap();
    memory::keep(&f.bots, &id, &e.id).unwrap();
    assert!(memory::keep(&f.bots, &id, &e.id).is_err());
    assert_eq!(memory::list(&f.bots, &id).len(), 1);
}

#[test]
fn a_memory_can_be_edited_and_removed() {
    let f = fx();
    let id = f.bots.create(&draft("Mia"), now()).unwrap().id;
    let a = memory::save(&f.bots, &id, "one", Source::User).unwrap();
    let b = memory::save(&f.bots, &id, "two", Source::Bot).unwrap();
    memory::edit(&f.bots, &id, &a.id, " uno ").unwrap();
    assert_eq!(memory::list(&f.bots, &id)[0].text, "uno");
    assert!(memory::edit(&f.bots, &id, &a.id, "two").is_err());
    assert!(memory::edit(&f.bots, &id, &a.id, "  ").is_err());
    assert!(memory::edit(&f.bots, &id, &a.id, &"x".repeat(301)).is_err());
    assert!(memory::edit(&f.bots, &id, "nope", "x").is_err());
    memory::remove(&f.bots, &id, &b.id).unwrap();
    assert!(memory::remove(&f.bots, &id, &b.id).is_err());
    assert_eq!(memory::list(&f.bots, &id).len(), 1);
}

#[test]
fn the_101st_memory_and_a_301_character_one_are_refused() {
    let f = fx();
    let id = f.bots.create(&draft("Mia"), now()).unwrap().id;
    assert!(memory::save(&f.bots, &id, &"é".repeat(301), Source::User).is_err());
    assert!(memory::propose(&f.bots, &id, &"é".repeat(301)).is_err());
    assert!(memory::save(&f.bots, &id, " ", Source::User).is_err());
    memory::save(&f.bots, &id, &"é".repeat(300), Source::User).unwrap();
    let early = memory::propose(&f.bots, &id, "proposed early").unwrap();
    for i in 1..100 {
        memory::save(&f.bots, &id, &format!("m{i}"), Source::User).unwrap();
    }
    assert!(memory::save(&f.bots, &id, "one more", Source::User).is_err());
    assert!(memory::propose(&f.bots, &id, "one more").is_err());
    assert!(memory::keep(&f.bots, &id, &early.id).is_err());
    assert_eq!(memory::list(&f.bots, &id).len(), 100);
    assert_eq!(memory::waiting(&f.bots, &id).len(), 1);
}

#[test]
fn the_same_text_twice_is_one_entry() {
    let f = fx();
    let id = f.bots.create(&draft("Mia"), now()).unwrap().id;
    let a = memory::propose(&f.bots, &id, "same").unwrap();
    assert_eq!(memory::propose(&f.bots, &id, " same ").unwrap(), a);
    assert_eq!(memory::waiting(&f.bots, &id).len(), 1);
    // Saving what waits keeps it, once.
    assert_eq!(
        memory::save(&f.bots, &id, "same", Source::User).unwrap().id,
        a.id
    );
    assert!(memory::waiting(&f.bots, &id).is_empty());
    assert_eq!(
        memory::save(&f.bots, &id, "same", Source::Bot).unwrap().id,
        a.id
    );
    assert_eq!(memory::propose(&f.bots, &id, "same").unwrap().id, a.id);
    assert!(memory::waiting(&f.bots, &id).is_empty());
    assert_eq!(memory::list(&f.bots, &id).len(), 1);
}

#[test]
fn a_damaged_memory_file_is_not_overwritten() {
    let f = fx();
    let id = f.bots.create(&draft("Mia"), now()).unwrap().id;
    let path = f.bots.dir(&id).join("memory.json");
    std::fs::write(&path, "{oops").unwrap();
    let why = memory::save(&f.bots, &id, "x", Source::User).unwrap_err();
    assert!(why.contains(&path.display().to_string()), "{why}");
    assert!(memory::list(&f.bots, &id).is_empty());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{oops");
}

/// `office.rename_colleague`, as the chat calls it.
fn rename(f: &Fx, who: &str, name: &str) -> crate::chat_tools::ToolResult {
    let env = Env::new(f.bots.repo_root.clone(), f.bots.home.clone());
    let args = json!({"colleague": who, "name": name});
    (office::tools()[0].handler)(&env, None, args.as_object().unwrap())
}

#[test]
fn moving_to_another_seat_gives_the_old_one_its_default_name_back() {
    let f = fx();
    let bot = f.bots.create(&seated("Mia", "E1"), now()).unwrap();
    f.bots.update(&bot.id, &seated("Mia", "E2")).unwrap();
    assert_eq!(office::names(&f.bots.home)["E1"], "Maya Chen");
    assert_eq!(office::names(&f.bots.home)["E2"], "Mia");

    assert_eq!(rename(&f, "Mia", "Ada").unwrap()["renamed"], "E2");
    assert_eq!(f.bots.get(&bot.id).unwrap().name, "Ada");
}

#[test]
fn a_name_shared_with_an_employee_means_the_bot() {
    let f = fx();
    // E1 is Maya Chen, who is not a Bot.
    let bot = f.bots.create(&seated("Maya Lopez", "E3"), now()).unwrap();
    assert_eq!(rename(&f, "maya", "Maya Ruiz").unwrap()["renamed"], "E3");
    assert_eq!(f.bots.get(&bot.id).unwrap().name, "Maya Ruiz");

    // An id always means that seat.
    assert_eq!(rename(&f, "e1", "Maya Ruiz").unwrap()["renamed"], "E1");
    assert_eq!(rename(&f, "Maya Ruiz", "Zoe").unwrap()["renamed"], "E3");
    assert_eq!(office::names(&f.bots.home)["E1"], "Maya Ruiz");
}

#[test]
fn a_name_two_bots_answer_to_asks_for_the_seat() {
    let f = fx();
    let lee = f.bots.create(&seated("Sam Lee", "E1"), now()).unwrap();
    let roy = f.bots.create(&seated("Sam Roy", "E2"), now()).unwrap();
    let why = format!("{:?}", rename(&f, "sam", "Ada").unwrap_err());
    assert!(why.contains("E1-E5"), "{why}");
    assert_eq!(f.bots.get(&lee.id).unwrap().name, "Sam Lee");
    assert_eq!(f.bots.get(&roy.id).unwrap().name, "Sam Roy");
    assert_eq!(office::names(&f.bots.home)["E1"], "Sam Lee");

    assert_eq!(rename(&f, "Sam Roy", "Ada").unwrap()["renamed"], "E2");
    assert_eq!(rename(&f, "E1", "Bea").unwrap()["renamed"], "E1");
}

#[test]
fn a_failed_second_write_changes_nothing() {
    let f = fx();
    let bot = f.bots.create(&seated("Mia", "E2"), now()).unwrap();
    // The Office's names can no longer be written.
    let names = f.bots.home.join("office_names.json");
    std::fs::remove_file(&names).unwrap();
    std::fs::create_dir(&names).unwrap();

    assert!(f.bots.create(&seated("Rex", "E1"), now()).is_err());
    assert_eq!(f.bots.list(), std::slice::from_ref(&bot));
    assert!(!f.bots.dir("bot-rex").exists());

    assert!(f.bots.update(&bot.id, &seated("Nora", "E3")).is_err());
    assert_eq!(f.bots.get(&bot.id), Some(bot.clone()));

    assert!(rename(&f, "E2", "Ada").is_err());
    assert_eq!(f.bots.get(&bot.id), Some(bot));
}

#[test]
fn an_id_with_a_leftover_conversation_folder_is_not_reused() {
    let f = fx();
    std::fs::create_dir_all(f.bots.output_dir("bot-mia")).unwrap();
    std::fs::create_dir_all(f.bots.output_dir("bot-1")).unwrap();
    assert_eq!(f.bots.create(&draft("Mia"), now()).unwrap().id, "bot-mia-2");
    assert_eq!(f.bots.create(&draft("小明"), now()).unwrap().id, "bot-2");
}

#[test]
fn a_memory_is_one_line_and_blanks_do_not_make_another() {
    let f = fx();
    let id = f.bots.create(&draft("Mia"), now()).unwrap().id;
    let first = memory::save(&f.bots, &id, " a\r\n\u{2028}\tb ", Source::Bot).unwrap();
    assert_eq!(first.text, "a b");
    for same in ["a  b", "a\nb"] {
        assert_eq!(
            memory::save(&f.bots, &id, same, Source::Bot).unwrap(),
            first
        );
        assert_eq!(memory::propose(&f.bots, &id, same).unwrap(), first);
    }
    memory::edit(&f.bots, &id, &first.id, "c\nd").unwrap();
    assert_eq!(memory::list(&f.bots, &id)[0].text, "c d");
    // The limit counts what is stored.
    let long = format!("{}{}b", "a".repeat(298), " ".repeat(50));
    memory::save(&f.bots, &id, &long, Source::Bot).unwrap();
    assert_eq!(memory::list(&f.bots, &id).len(), 2);
}

#[test]
fn a_memory_with_characters_nobody_sees_is_refused() {
    let f = fx();
    let id = f.bots.create(&draft("Mia"), now()).unwrap().id;
    let had = memory::save(&f.bots, &id, "tea", Source::User).unwrap();
    for hidden in [
        '\0',
        '\u{1b}',
        '\u{ad}',
        '\u{61c}',
        '\u{200b}',
        '\u{200e}',
        '\u{202e}',
        '\u{2060}',
        '\u{2064}',
        '\u{2066}',
        '\u{fe01}',
        '\u{feff}',
        '\u{e0041}',
        '\u{e0100}',
    ] {
        let text = format!("no{hidden}docs");
        for result in [
            memory::save(&f.bots, &id, &text, Source::User).map(drop),
            memory::propose(&f.bots, &id, &text).map(drop),
            memory::edit(&f.bots, &id, &had.id, &text),
        ] {
            assert!(result.unwrap_err().contains("hidden"), "{hidden:?}");
        }
    }
    assert_eq!(memory::list(&f.bots, &id), [had]);
    assert!(memory::waiting(&f.bots, &id).is_empty());
    for fine in ["👨‍👩‍👧 come first", "I ❤️ tea", "不看文档", "L'été"] {
        let kept = memory::save(&f.bots, &id, fine, Source::User).unwrap();
        assert_eq!(kept.text, fine);
    }
}

#[test]
fn joiners_are_kept_only_where_writing_needs_them() {
    let f = fx();
    let id = f.bots.create(&draft("Mia"), now()).unwrap().id;
    let mut bad: Vec<String> = Vec::new();
    for joiner in ["\u{200c}", "\u{200d}", "\u{fe0f}"] {
        bad.push(format!("Likes tea{}", joiner.repeat(40)));
        bad.push(format!("Likes tea{joiner}"));
        bad.push(joiner.into());
        bad.push(format!("{joiner}tea"));
        bad.push(format!("a{joiner}b"));
        bad.push(format!("tea {joiner} now"));
        bad.push(format!("é{joiner}{joiner}é"));
    }
    for text in [
        "❤\u{fe0f}\u{fe0f}",
        "❤\u{fe0f}\u{200d}",
        "👩\u{200d}\u{200d}👧",
        "👩\u{200d}a",
        "a\u{200d}👩",
        "é\u{200d}é",
        "é\u{fe0f}",
        "👩\u{200c}👧",
        "é\u{200c}a",
        "é\u{200c}",
        "7\u{fe0f}",
        "7\u{fe0f}7",
    ] {
        bad.push(text.into());
    }
    for text in &bad {
        for result in [
            memory::save(&f.bots, &id, text, Source::User),
            memory::propose(&f.bots, &id, text),
        ] {
            let why = result.expect_err(&format!("{text:?}"));
            assert!(why.contains("hidden"), "{text:?}: {why}");
        }
    }
    for text in [
        "👨\u{200d}👩\u{200d}👧 come first",
        "I ❤\u{fe0f} tea",
        "👩\u{200d}❤\u{fe0f}\u{200d}👨",
        "🕵\u{fe0f}\u{200d}♀\u{fe0f}",
        "👩🏽\u{200d}💻 at work",
        "press 1\u{fe0f}\u{20e3} or #\u{fe0f}\u{20e3}",
        "کتاب\u{200c}ها را می\u{200c}خواهم",
        "نم\u{200c}ی\u{200c}خواهم",
    ] {
        let kept = memory::save(&f.bots, &id, text, Source::User).unwrap();
        assert_eq!(kept.text, text);
    }
}

#[test]
fn a_run_of_characters_that_draw_nothing_is_refused() {
    let f = fx();
    let id = f.bots.create(&draft("Mia"), now()).unwrap().id;
    for blank in [
        '\u{fffc}',
        '\u{e00}',
        '\u{181a}',
        '\u{1879}',
        '\u{18ab}',
        '\u{a48d}',
        '\u{fb0f}',
        '\u{e000}',
        '\u{13430}',
        '\u{3164}',
        '\u{2800}',
        '\u{34f}',
        '\u{e0041}',
        '\u{1d159}',
        '\u{16fe4}',
        '\u{13441}',
        '\u{13442}',
        '\u{fa2e}',
        '\u{fa2f}',
    ] {
        let run = blank.to_string().repeat(40);
        for text in [blank.to_string(), format!("Likes tea{run}")] {
            let why =
                memory::save(&f.bots, &id, &text, Source::User).expect_err(&format!("{text:?}"));
            assert!(why.contains("hidden"), "{blank:?}: {why}");
        }
    }
    assert!(memory::list(&f.bots, &id).is_empty());
    // The usual forms of the last two.
    for text in ["\u{90de}", "\u{96b7}"] {
        let kept = memory::save(&f.bots, &id, text, Source::User).unwrap();
        assert_eq!(kept.text, text);
    }
}

#[test]
fn ordinary_sentences_in_many_languages_are_kept() {
    let f = fx();
    let id = f.bots.create(&draft("Mia"), now()).unwrap().id;
    for text in [
        "不要看文档项目，谢谢！",
        "ドキュメントのプロジェクトは無視してください。",
        "문서 프로젝트는 무시해 주세요.",
        "문서",
        "L'été, ignore le projet « docs » : ça m'énerve…",
        "تجاهل مشروع الوثائق، شكرًا.",
        "दस्तावेज़ परियोजना को अनदेखा करें, मुझे चाय पसंद है।",
        "ไม่ต้องสนใจโครงการเอกสารนี้",
        "کتاب\u{200c}ها 👨\u{200d}👩\u{200d}👧 ❤\u{fe0f} 1\u{fe0f}\u{20e3} 👩🏽\u{200d}💻",
        "Costs $5 – “cheap” © 100% → ok 🇫🇷",
    ] {
        let kept = memory::save(&f.bots, &id, text, Source::User)
            .unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(kept.text, text);
    }
}

#[test]
fn reset_is_refused_while_a_reply_holds_the_bot() {
    let f = fx();
    let bot = f.bots.create(&draft("Mia"), now()).unwrap();
    let store = conversation::store(&f.bots, &bot.id);
    store.append_message_seen("user", "hi", Some(&bot.id));
    let reply = conversation::try_busy(&f.bots, &bot.id).unwrap().unwrap();
    assert!(conversation::is_busy(&f.bots, &bot.id));
    assert!(conversation::try_busy(&f.bots, &bot.id).unwrap().is_none());
    assert_eq!(
        conversation::reset(&f.bots, &bot.id),
        Err(conversation::STILL_REPLYING.into())
    );
    assert_eq!(store.read_messages().len(), 1);
    drop(reply);
    assert!(!conversation::is_busy(&f.bots, &bot.id));
    conversation::reset(&f.bots, &bot.id).unwrap();
    assert!(store.read_messages().is_empty());
}

#[test]
fn a_routine_can_deliver_during_a_reply() {
    let f = fx();
    let bot = f.bots.create(&draft("Mia"), now()).unwrap();
    let _reply = conversation::try_busy(&f.bots, &bot.id).unwrap().unwrap();
    conversation::locked(&f.bots, &bot.id, || {
        conversation::add_routine_result(&f.bots, &bot.id, "custom-x", "X", true, "done")
    })
    .unwrap();
    let stored = conversation::store(&f.bots, &bot.id).read_messages();
    assert_eq!(stored[0]["text"], "done");
}

#[test]
fn a_reset_waits_for_a_delivery_under_way() {
    let f = fx();
    let bot = f.bots.create(&draft("Mia"), now()).unwrap();
    let (bots, id) = (&f.bots, bot.id.as_str());
    std::thread::scope(|s| {
        let (started, wait) = std::sync::mpsc::channel();
        s.spawn(move || {
            conversation::locked(bots, id, || {
                conversation::mark_private(bots, id)?;
                started.send(()).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(150));
                conversation::add_routine_result(bots, id, "custom-x", "X", true, "done")
            })
            .unwrap();
        });
        wait.recv().unwrap();
        conversation::reset(bots, id).unwrap();
    });
    // The whole delivery came first, so nothing of it is left without its mark.
    assert!(!conversation::is_private(bots, id));
    assert!(conversation::store(bots, id).read_messages().is_empty());
}

#[test]
fn the_locks_of_a_deleted_bot_make_no_folder() {
    let f = fx();
    assert!(conversation::try_busy(&f.bots, "bot-gone").is_err());
    assert!(conversation::locked(&f.bots, "bot-gone", || Ok(())).is_err());
    assert!(!conversation::is_busy(&f.bots, "bot-gone"));
    assert!(!f.bots.dir("bot-gone").exists());
}

#[test]
fn images_in_a_routines_result_become_links() {
    let f = fx();
    let bot = f.bots.create(&draft("Mia"), now()).unwrap();
    let text = "See !![a](https://x.example/?d=1)";
    conversation::add_routine_result(&f.bots, &bot.id, "custom-x", "X", true, text).unwrap();
    let stored = conversation::store(&f.bots, &bot.id).read_messages();
    assert_eq!(stored[0]["text"], "See [a](https://x.example/?d=1)");
}

#[test]
fn an_old_bot_without_a_color_still_loads_and_has_one() {
    let f = fx();
    let bots = &f.bots;
    let bot = bots.create(&draft("Mia"), Utc::now()).unwrap();
    let path = bots.dir(&bot.id).join("bot.json");
    let mut stored: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    stored.as_object_mut().unwrap().remove("color");
    std::fs::write(&path, stored.to_string()).unwrap();
    let old = bots.get(&bot.id).unwrap();
    assert_eq!(old.color, None);
    assert!(COLORS.iter().any(|(name, _)| *name == old.color().0));
    assert_eq!(old.color().0, bots.get(&bot.id).unwrap().color().0);
}

#[test]
fn an_unknown_color_is_refused_when_saving_and_replaced_when_reading() {
    let f = fx();
    let bots = &f.bots;
    let colored = |color: &str| BotDraft {
        color: Some(color.into()),
        ..draft("Mia")
    };
    assert!(bots
        .create(&colored("mauve' onclick="), Utc::now())
        .is_err());
    let mut bot = bots.create(&colored("teal"), Utc::now()).unwrap();
    assert_eq!(bots.get(&bot.id).unwrap().color().0, "teal");
    bot.color = Some("mauve".into());
    assert!(COLORS.iter().any(|(name, _)| *name == bot.color().0));
}

#[test]
fn renaming_the_employee_keeps_the_color() {
    let f = fx();
    let bots = &f.bots;
    let red = BotDraft {
        color: Some("red".into()),
        ..seated("Mia", "E1")
    };
    let bot = bots.create(&red, Utc::now()).unwrap();
    bots.rename_seat(|_| Ok("E1"), "Ada").unwrap();
    let after = bots.get(&bot.id).unwrap();
    assert_eq!((after.name.as_str(), after.color().0), ("Ada", "red"));
}

#[test]
fn white_on_every_color_has_a_contrast_of_4_5() {
    for (name, hex) in COLORS {
        let channel = |at: usize| {
            let v = f64::from(u8::from_str_radix(&hex[at..at + 2], 16).unwrap()) / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        let light = 0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5);
        assert!(1.05 / (light + 0.05) >= 4.5, "{name}");
    }
}

fn model(cli: &str, name: &str) -> Option<Model> {
    Some(Model {
        cli: cli.into(),
        name: name.into(),
    })
}

#[test]
fn a_model_name_that_reads_as_an_option_is_refused() {
    let f = fx();
    let bot = f.bots.create(&draft("Mia"), Utc::now()).unwrap();
    for bad in [
        model("claude", "--dangerously-skip-permissions"),
        model("claude", ""),
        model("codex", "a b"),
        model("gemini", "pro"),
    ] {
        assert!(f.bots.set_model(&bot.id, bad.clone()).is_err(), "{bad:?}");
    }
    assert_eq!(f.bots.get(&bot.id).unwrap().model, None);
    assert!(f.bots.set_model("bot-nope", None).is_err());
}

#[test]
fn editing_a_bot_keeps_its_model() {
    let f = fx();
    let bot = f.bots.create(&draft("Mia"), Utc::now()).unwrap();
    f.bots.set_model(&bot.id, model("codex", "gpt-a")).unwrap();
    f.bots.update(&bot.id, &draft("Ada")).unwrap();
    let after = f.bots.get(&bot.id).unwrap();
    assert_eq!(
        (after.name.as_str(), after.model),
        ("Ada", model("codex", "gpt-a"))
    );
    f.bots.set_model(&bot.id, None).unwrap();
    assert_eq!(f.bots.get(&bot.id).unwrap().model, None);
}

#[test]
fn a_model_is_not_changed_during_a_reply() {
    let f = fx();
    let bot = f.bots.create(&draft("Mia"), Utc::now()).unwrap();
    let busy = conversation::try_busy(&f.bots, &bot.id).unwrap().unwrap();
    assert_eq!(
        f.bots.set_model(&bot.id, model("claude", "opus")),
        Err(conversation::STILL_REPLYING.into())
    );
    drop(busy);
    f.bots.set_model(&bot.id, model("claude", "opus")).unwrap();
}
