//! The Office seat of a Bot: a control in its Settings, and what a form says about it.

use crate::ui::bots_chat;
use crate::ui::pages::loops_common::custom_select;
use crate::ui::pyfmt::{escape as h, Form};
use crate::ui::routes::UiCtx;
use loopx_core::bots::{Bot, Bots};
use loopx_core::chat_tools::office;

/// The value of "No seat": a form drops an empty one, as if it had said nothing.
const NONE: &str = "none";

/// The seats of the employees who are no Bot, and the one `bot` has.
pub(super) fn free(bots: &Bots, bot: Option<&Bot>) -> Vec<&'static str> {
    let mut others = bots.list();
    others.retain(|b| Some(&b.id) != bot.map(|b| &b.id));
    let taken = |id: &str| others.iter().any(|b| b.office_id.as_deref() == Some(id));
    let seats = office::DEFAULT_NAMES.into_iter().map(|(id, _)| id);
    seats.filter(|id| !taken(id)).collect()
}

/// The seat `form` asks for; or the one `bot` has now, and who took the other
/// meanwhile. A form that names no seat of the Office changes nothing.
pub(super) fn chosen(bots: &Bots, form: &Form, bot: Option<&Bot>) -> (Option<String>, Option<String>) {
    let now = bot.and_then(|b| b.office_id.clone());
    let asked = match form.first("seat").map(str::trim) {
        Some(NONE) => return (None, None),
        Some(asked) if office::DEFAULT_NAMES.iter().any(|(id, _)| *id == asked) => asked,
        _ => return (now, None),
    };
    if free(bots, bot).contains(&asked) {
        return (Some(asked.into()), None);
    }
    let sits_there = |b: &Bot| b.office_id.as_deref() == Some(asked);
    (now, bots.list().into_iter().find(sits_there).map(|b| b.name))
}

/// The control in the Settings of `bot`, with `seat` chosen.
pub(super) fn row(ctx: &UiCtx, bot: &Bot, seat: Option<&str>) -> String {
    let names = office::names(&ctx.state.home_dir);
    let name = |id: &str| names[id].as_str().unwrap_or(id).to_string();
    let free = free(&bots_chat::bots(ctx.state), Some(bot));
    let mut options = vec![(NONE.to_string(), ctx.t("No seat"))];
    options.extend(free.into_iter().map(|id| (id.to_string(), name(id))));
    let label = h(&ctx.t("Office seat"));
    let select = custom_select("seat", &options, Some(seat.unwrap_or(NONE)), None);
    // Its button says only what is chosen, so it takes its name from the label as well.
    let select = select.replacen(
        "class='custom-select-trigger'",
        "class='custom-select-trigger' id='bot-seat' aria-labelledby='bot-seat-label bot-seat'",
        1,
    );
    format!(
        "<div class='bot-field bot-seat'><span class='bot-label' id='bot-seat-label'>{label}</span>{select}<p class='bot-hint'>{}</p></div>",
        h(&ctx.t("The colleague who is this Bot in the Office. They take its name."))
    )
}

#[cfg(test)]
mod tests {
    use crate::ui::bots_chat;
    use crate::ui::pyfmt::Form;
    use crate::ui::routes::{Registry, UiCtx, UiRequest, UiResponse};
    use crate::ui::state::UiState;
    use loopx_core::bots::{Bot, BotDraft, Bots};
    use loopx_core::chat_tools::office;
    use serde_json::Value;

    struct Fx {
        _dir: tempfile::TempDir,
        state: UiState,
    }

    fn fx() -> Fx {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("loops.json"), "[]").unwrap();
        let state = UiState::explicit(dir.path(), &home, dir.path(), dir.path(), "tok", None);
        Fx { _dir: dir, state }
    }

    impl Fx {
        fn bots(&self) -> Bots {
            bots_chat::bots(&self.state)
        }

        fn bot(&self, name: &str, seat: Option<&str>) -> Bot {
            let draft = BotDraft {
                name: name.into(),
                job: "Watch my issues".into(),
                tools: vec!["web.search".into()],
                budget_usd: 0.5,
                office_id: seat.map(String::from),
                color: None,
            };
            self.bots().create(&draft, chrono::Utc::now()).unwrap()
        }

        fn seat_of(&self, bot: &Bot) -> Option<String> {
            self.bots().get(&bot.id).unwrap().office_id
        }

        fn name_of(&self, seat: &str) -> Value {
            office::names(&self.state.home_dir)[seat].clone()
        }

        fn dispatch(&self, req: &UiRequest) -> UiResponse {
            Registry::with_pages().dispatch(&self.state, req).expect("route")
        }

        fn settings(&self, bot: &Bot) -> String {
            self.dispatch(&UiRequest::get(&format!("/bots/{}?view=settings", bot.id))).body_text()
        }

        fn save(&self, bot: &Bot, more: &str) -> UiResponse {
            let form = format!("csrf_token=tok&name={}&job=Typed+job&source=web&budget_usd=0.75{more}", bot.name);
            self.dispatch(&UiRequest::new("POST".parse().unwrap(), &format!("/bots/{}/edit", bot.id)).with_body(form))
        }
    }

    const SETTINGS_TAKEN: &str = "Rex took that seat in the Office. Choose another one, or save again to keep this Bot where it is.";

    /// The seat control's `(value, label, selected)`.
    fn choices(html: &str) -> Vec<(String, String, bool)> {
        let select = html.split("<select name='seat'").nth(1).expect("the control").split("</select>").next().unwrap();
        let options = select.split("<option value='").skip(1);
        let one = |o: &str| {
            let (value, rest) = o.split_once('\'').unwrap();
            let (tag, label) = rest.split_once('>').unwrap();
            (value.to_string(), label.split('<').next().unwrap().to_string(), tag.contains("selected"))
        };
        options.map(one).collect()
    }

    fn row(value: &str, label: &str, selected: bool) -> (String, String, bool) {
        (value.into(), label.into(), selected)
    }

    #[test]
    fn settings_offer_none_the_own_seat_and_the_employees_who_are_no_bot() {
        let f = fx();
        let mia = f.bot("Mia", Some("E2"));
        f.bot("Rex", Some("E4"));
        let html = f.settings(&mia);
        assert_eq!(
            choices(&html),
            [
                row("none", "No seat", false),
                row("E1", "Maya Chen", false),
                row("E2", "Mia", true),
                row("E3", "Sofia Martins", false),
                row("E5", "Priya Nair", false),
            ]
        );
        assert_eq!(html.matches("class='bot-form'").count(), 1, "one form, one Save");
        let ada = f.bot("Ada", None);
        assert_eq!(choices(&f.settings(&ada))[0], row("none", "No seat", true));
    }

    #[test]
    fn save_gives_moves_and_takes_the_seat_and_the_employee_shares_the_name() {
        let f = fx();
        let mia = f.bot("Mia", None);
        assert_eq!(f.save(&mia, "&seat=E1").status, 303);
        assert_eq!((f.seat_of(&mia).as_deref(), f.name_of("E1")), (Some("E1"), "Mia".into()));
        f.save(&mia, "&seat=E3");
        assert_eq!((f.seat_of(&mia).as_deref(), f.name_of("E3")), (Some("E3"), "Mia".into()));
        assert_eq!(f.name_of("E1"), "Maya Chen");
        f.save(&mia, "&seat=none");
        assert_eq!((f.seat_of(&mia), f.name_of("E3")), (None, "Mia".into()));
        // A request that says nothing about the seat, or nonsense, leaves it alone.
        f.save(&mia, "&seat=E5");
        for other in ["", "&seat=E9", "&seat=%3Cb%3E"] {
            f.save(&mia, other);
            assert_eq!(f.seat_of(&mia).as_deref(), Some("E5"), "{other}");
        }
    }

    #[test]
    fn a_seat_taken_meanwhile_is_refused_and_what_was_typed_stays() {
        let f = fx();
        let mia = f.bot("Mia", Some("E2"));
        f.bot("Rex", Some("E1"));
        let answer = f.save(&mia, "&seat=E1");
        assert_eq!(answer.status, 200);
        let html = answer.body_text();
        assert!(html.contains(SETTINGS_TAKEN), "{html}");
        assert!(html.contains("Typed job</textarea>") && html.contains("value='0.75'"), "{html}");
        assert!(choices(&html).contains(&row("E2", "Mia", true)), "the next Save keeps its seat, as it says");
        assert!(choices(&html).iter().all(|c| c.0 != "E1"));
        let kept = f.bots().get(&mia.id).unwrap();
        assert_eq!((kept.office_id.as_deref(), kept.job.as_str()), (Some("E2"), "Watch my issues"));
        let to = f.save(&mia, "&seat=E2");
        assert_eq!(Form::parse(to.header("location").unwrap().split_once('?').unwrap().1).first("ok"), Some("1"));
        assert_eq!(f.seat_of(&mia).as_deref(), Some("E2"));

        let ada = f.bot("Ada", None);
        let html = f.save(&ada, "&seat=E1").body_text();
        assert!(html.contains(SETTINGS_TAKEN) && choices(&html).contains(&row("none", "No seat", true)), "{html}");
    }

    #[test]
    fn a_seat_taken_between_the_two_checks_gives_the_same_message() {
        let f = fx();
        let mia = f.bot("Mia", Some("E2"));
        let request = |seat: &str| {
            let form = format!("name=Mia&job=Typed&source=web&budget_usd=0.75&seat={seat}");
            UiRequest::new("POST".parse().unwrap(), "/bots/x").with_body(form)
        };
        let req = request("E1");
        let ctx = UiCtx::new(&f.state, &req);
        // Rex sits down after the page looked and before core does.
        let refused = super::super::save_form(&ctx, Some(&mia), |draft| {
            f.bot("Rex", Some("E1"));
            f.bots().update(&mia.id, draft)
        });
        let (values, why) = refused.expect_err("the seat is taken");
        assert_eq!(why, SETTINGS_TAKEN);
        assert_eq!((values.seat.as_deref(), values.job.as_str()), (Some("E2"), "Typed"));

        let new = request("E5");
        let refused = super::super::save_form(&UiCtx::new(&f.state, &new), None, |draft| {
            f.bot("Zed", Some("E5"));
            f.bots().create(draft, chrono::Utc::now())
        });
        let (values, why) = refused.expect_err("the seat is taken");
        assert_eq!(why, "Zed took that seat in the Office. Save again to add this Bot without a seat.");
        assert_eq!(values.seat, None);

        // Any other refusal is said as it is.
        let other = request("E3");
        let refused = super::super::save_form(&UiCtx::new(&f.state, &other), Some(&mia), |_| Err("Saved".into()));
        let (values, why) = refused.expect_err("refused");
        assert_eq!((values.seat.as_deref(), why.as_str()), (Some("E3"), "Saved"));
    }
}
