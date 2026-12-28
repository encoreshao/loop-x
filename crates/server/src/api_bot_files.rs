//! `POST /api/bots/:id/files`: the raw file in, what was stored out. A route of its own, because
//! the page registry takes at most 1 MB. Same-origin pages and the Mac app (with the lock-file
//! token) may call it.

use crate::api::{authorized_to_write, host_allowed, json_error, Shared};
use crate::ui::i18n::{self, resolve_language};
use crate::ui::{bots_chat, pyfmt};
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use loopx_core::bots::extract::Tools;
use loopx_core::bots::files;
use serde_json::json;

pub fn routes() -> Router<Shared> {
    Router::new().route(
        "/api/bots/:id/files",
        post(upload).layer(DefaultBodyLimit::max(files::MAX_BYTES)),
    )
}

async fn upload(
    State(s): State<Shared>,
    Path(bot): Path<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    if !host_allowed(&headers) {
        return json_error(StatusCode::FORBIDDEN, "forbidden host");
    }
    if !authorized_to_write(&headers, &s) {
        return json_error(StatusCode::FORBIDDEN, "missing or wrong token");
    }
    let text = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let lang = resolve_language(
        text(header::COOKIE.as_str()),
        text(header::ACCEPT_LANGUAGE.as_str()),
    );
    let refused = |status, error: &str| json_error(status, &i18n::t(lang, error, &[]));
    let body = match body {
        Ok(body) => body,
        Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            return refused(StatusCode::PAYLOAD_TOO_LARGE, files::TOO_LARGE)
        }
        Err(e) => return json_error(e.status(), &e.body_text()),
    };
    let bots = bots_chat::bots(&s.ui);
    if bots.get(&bot).is_none() {
        return refused(StatusCode::NOT_FOUND, "This Bot no longer exists");
    }
    let name = pyfmt::unquote(text("x-file-name").unwrap_or_default());
    let now = s.ui.now();
    let stored = tokio::task::spawn_blocking(move || {
        files::add(&bots, &bot, &name, &body, &Tools::live(), now)
    })
    .await
    .unwrap_or_else(|_| Err("internal error".into()));
    match stored {
        Ok(f) => Json(
            json!({"id": f.id, "name": f.name, "kind": f.kind, "size": f.size,
            "cut": f.cut, "label": bots_chat::size_label(f.size)}),
        )
        .into_response(),
        Err(e) => refused(StatusCode::UNPROCESSABLE_ENTITY, &e),
    }
}

#[cfg(test)]
mod tests {
    use crate::api::{router, AppState};
    use crate::ui::bots_chat;
    use axum::body::Body;
    use axum::http::Request;
    use loopx_core::bots::{conversation, files, BotDraft, Bots};
    use serde_json::Value;
    use tower::ServiceExt;

    const PAGE: (&str, &str) = ("origin", "http://127.0.0.1:8420");

    struct Fx {
        _dir: tempfile::TempDir,
        app: crate::api::Shared,
        bots: Bots,
        bot: String,
    }

    fn fx() -> Fx {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let ui = crate::ui::UiState::explicit(
            &dir.path().join("repo"),
            &home,
            &dir.path().join("user"),
            &dir.path().join("update"),
            "tok",
            None,
        );
        let bots = bots_chat::bots(&ui);
        let draft = BotDraft {
            name: "Mia".into(),
            job: "Watch my issues".into(),
            tools: vec!["web.search".into()],
            budget_usd: 0.5,
            office_id: None,
            color: None,
        };
        let bot = bots.create(&draft, chrono::Utc::now()).unwrap().id;
        let mut app = AppState::with_home(dir.path().join("repo"), "secret-token".into(), home);
        std::sync::Arc::get_mut(&mut app).unwrap().ui = std::sync::Arc::new(ui);
        Fx {
            _dir: dir,
            app,
            bots,
            bot,
        }
    }

    impl Fx {
        async fn post(&self, bot: &str, headers: &[(&str, &str)], body: Vec<u8>) -> (u16, Value) {
            let mut req =
                Request::post(format!("/api/bots/{bot}/files")).header("host", "127.0.0.1:8420");
            for (k, v) in headers {
                req = req.header(*k, *v);
            }
            let req = req.body(Body::from(body)).unwrap();
            let resp = router(self.app.clone()).oneshot(req).await.unwrap();
            let code = resp.status().as_u16();
            let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
                .await
                .unwrap();
            (code, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
        }
        fn stored(&self) -> bool {
            self.bots.output_dir(&self.bot).join("files").exists()
        }
    }

    #[tokio::test]
    async fn an_upload_needs_the_origin_or_the_token() {
        let f = fx();
        for headers in [&[][..], &[("origin", "http://evil.example")][..]] {
            assert_eq!(f.post(&f.bot, headers, b"hello".to_vec()).await.0, 403);
        }
        let rebound = [("host", "evil.example"), ("origin", "http://evil.example")];
        let req = Request::post(format!("/api/bots/{}/files", f.bot));
        let req = rebound.iter().fold(req, |r, (k, v)| r.header(*k, *v));
        let answer = router(f.app.clone())
            .oneshot(req.body(Body::from("hello")).unwrap())
            .await;
        assert_eq!(answer.unwrap().status().as_u16(), 403);
        assert!(!f.stored() && !conversation::is_private(&f.bots, &f.bot));
        assert_eq!(f.post(&f.bot, &[PAGE], b"hello".to_vec()).await.0, 200);
        let token = [("x-loopx-token", "secret-token")];
        assert_eq!(f.post(&f.bot, &token, b"hello".to_vec()).await.0, 200);
    }

    #[tokio::test]
    async fn an_upload_over_20_mb_is_refused() {
        let f = fx();
        for size in [files::MAX_BYTES + 1, files::MAX_BYTES + 2_000_000] {
            let (code, v) = f.post(&f.bot, &[PAGE], vec![b'a'; size]).await;
            assert_eq!((code, v["error"].as_str()), (413, Some(files::TOO_LARGE)));
        }
        assert!(!f.stored());
    }

    #[tokio::test]
    async fn an_upload_with_a_chinese_name_keeps_it() {
        let f = fx();
        let name = crate::ui::pyfmt::quote("季度 计划.md", "");
        let (code, v) = f
            .post(&f.bot, &[PAGE, ("x-file-name", &name)], b"hello".to_vec())
            .await;
        assert_eq!(code, 200, "{v}");
        assert_eq!(
            (v["name"].as_str(), v["kind"].as_str()),
            (Some("季度 计划.md"), Some("text"))
        );
        assert_eq!(
            (v["size"].as_u64(), v["cut"].as_bool()),
            (Some(5), Some(false))
        );
        assert_eq!(v["label"], "1 KB");
        let file = files::get(&f.bots, &f.bot, v["id"].as_str().unwrap()).unwrap();
        assert!(!file.sent && conversation::is_private(&f.bots, &f.bot));
    }

    #[tokio::test]
    async fn an_upload_to_a_deleted_bot_is_a_404_and_makes_no_folder() {
        let f = fx();
        for id in ["bot-gone", "..", "%2e%2e%2f"] {
            assert_eq!(f.post(id, &[PAGE], b"hello".to_vec()).await.0, 404, "{id}");
        }
        assert!(!f.bots.output_dir("bot-gone").exists());
    }

    #[tokio::test]
    async fn errors_are_translated() {
        let f = fx();
        let zip = b"PK\x03\x04garbage".to_vec();
        let (code, v) = f
            .post(&f.bot, &[PAGE, ("accept-language", "fr")], zip)
            .await;
        assert_eq!(code, 422);
        let error = v["error"].as_str().unwrap();
        assert!(
            error.contains("fichier") && !error.contains("file "),
            "{error}"
        );
        use crate::ui::i18n::{t, Lang};
        use loopx_core::bots::extract;
        for text in [
            files::TOO_LARGE,
            files::FULL,
            files::TOO_MANY,
            files::SENT,
            files::GONE,
            files::NEW_CONVERSATION,
            extract::OTHER_KIND,
            extract::BROKEN,
            extract::LOCKED,
            extract::NO_TEXT,
            extract::SLOW,
            extract::TOO_MUCH,
        ] {
            for lang in [Lang::Ja, Lang::Zh, Lang::Fr] {
                assert_ne!(t(lang, text, &[]), text, "{lang:?}");
            }
        }
    }
}
