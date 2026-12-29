<p align="center">
  <img src="assets/logo.png" alt="LoopX logo" width="200" height="200">
</p>

<p align="center">
  <a href="README.md">English</a> | <b>日本語</b> | <a href="README.zh-CN.md">简体中文</a> | <a href="README.fr.md">Français</a>
</p>

<h1 align="center">LoopX Engineering</h1>

<p align="center">
  <a href="https://github.com/encoreshao/loop-x/actions/workflows/rust.yml"><img src="https://github.com/encoreshao/loop-x/actions/workflows/rust.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="License: MIT"></a>
  <a href="https://github.com/encoreshao/loop-x/releases/latest"><img src="https://img.shields.io/badge/releases-download-brightgreen" alt="Releases"></a>
  <img src="https://img.shields.io/badge/platform-macOS-lightgrey" alt="Platform">
</p>

<p align="center"><strong>Issue、メール、ステータス確認の日々の雑務から、あなたの時間を取り戻します。</strong></p>

<p align="center"><b><a href="https://github.com/encoreshao/loop-x/releases/latest">⬇ macOS 版 LoopX をダウンロード</a></b> · または <code>brew install encoreshao/tap/loopx</code></p>

---

LoopX は、macOS 向けのローカルファーストな AI エージェントのオーケストレーションプラットフォームです。専門化された AI エージェントをスケジュールに沿って動かし、エンジニアリングの業務や日々のナレッジワークを自動化します。あなたが注意を向けるのは、判断が必要なことだけで済みます。

- **ループ。** それぞれが独自のタスク仕様、スケジュール、実行履歴を持つ、独立して設定できるワークフローです。
- **AI エージェント。** Claude Code、Codex、Gemini、Kimi、Cursor などのコーディングエージェントがタスクを考え、作業を行います。
- **あなたのエージェントをそのまま。** LoopX はモデルを同梱せず、トークンも販売しません。すでに使って料金を払っている AI CLI（Claude Code、Codex、Gemini、Kimi、Cursor のサブスクリプションや API キー）を動かすので、AI の追加料金も新しいアカウントも不要です。設定 → AI CLI でいつでも切り替えられます。
- **オーケストレーション。** LoopX は各ループを個別に実行・管理し、タスクの発見からレビュー可能な成果物までを進めます。
- **人が判断する。** エージェントは Issue の修正やマージリクエスト、返信、ブリーフの下書きを作成します。マージなどの重要な操作は人が握ります。
- **ローカルファースト。** すべて Mac 上で、既存のツールと認証情報を使って動作します。

何をしたかはローカルのアプリで確認できます。表示は **ダッシュボード**（ループ、実行、設定）と **オフィス**（チャット付きの 3D オフィスで、エージェントと話せます）の 2 つで、いつでも切り替えられます。

## 目標と使命

**使命。** エンジニアの集中力を取り戻すこと。定型のトリアージ、ステータス確認、最初の下書きに、人の最も大切な時間を使うべきではありません。

**目標。** 繰り返しの作業を最初から最後まで、安全かつ見える形でこなし、判断が必要な場面で人に引き継ぐこと。

- **できることは完了させる。** Issue の修正、返信の下書き、ブリーフの作成を行い、オープンなマージリクエスト、下書き、コメントで止まります。
- **迷ったら尋ねる。** 不明確な作業は推測せず、質問または `loop:needs-human` ラベルでエスカレーションします。
- **検証できる。** 実行のたびに履歴、ログ、ダッシュボードの記録が残るので、何が起きたか、なぜそうなったかを確認できます。
- **あくまであなたのもの。** あなたの Mac、あなたのツール、あなたの Keychain で動きます。ホスティングされるものはありません。

## ベストプラクティス

1. **小さく始める。** 最初は GitLab Issue ループとトピック監視ループだけをオンにし、よく知っているプロジェクトを 1〜2 件登録します。
2. **スケジュール前に 1 回実行する。** `loopx run issue-loop` を手動で実行し、結果を確認してからスケジューラーを読み込みます。
3. **エージェントが選んだチェックを確認する。** エージェントが各プロジェクトの lint とテストのコマンドを判断し、Live ビューの各 Issue の下に記録します。ループ自身が再実行して通ったときだけマージリクエストが開かれます。保存済みの `lint_cmd`/`test_cmd` は出発点のヒントです。
4. **すべてのマージリクエストをレビューする。** LoopX はオープンなマージリクエストで止まります。チームメイトの変更と同じように差分を読んでください。
5. **明確な Issue を書く。** 期待する動作と再現手順を含めます。明確な Issue には修正が、曖昧な Issue には質問が返ります。
6. **gate 検証モード（デフォルト）のままにする。** ループ自身がチェックを再実行し、失敗時にはエスカレーションします。
7. **シークレットは Keychain に置く。** トークンはダッシュボードから追加し、設定ファイルや Issue 本文には書かないでください。
8. **`loopx doctor` を実行する。** インストール後とアップグレード後に実行します。
9. **ループは 1 つずつ有効にする。** 次を追加する前に、ダッシュボードの **Runs** を確認します。
10. **プロンプトの変更は評価する。** エージェントの指示を編集したら、前後で `loopx loop eval --golden` を実行して比較します。

## 目次

- [目標と使命](#目標と使命)
- [ベストプラクティス](#ベストプラクティス)
- [仕組み](#仕組み)
- [ループ](#ループ)
- [必要要件](#必要要件)
- [クイックスタート](#クイックスタート)
- [ディレクトリ構成](#ディレクトリ構成)
- [設定](#設定)
- [実行方法](#実行方法)
- [ダッシュボード](#ダッシュボード)
- [コネクタ](#コネクタ)
- [スクリプトリファレンス](#スクリプトリファレンス)
- [安全上の境界](#安全上の境界)
- [テスト](#テスト)
- [プロジェクトドキュメント](#プロジェクトドキュメント)
- [ライセンス](#ライセンス)



## 仕組み

スケジュールされた各実行（`loopx run issue-loop`）では次のことを行います。

1. 設定内のすべてのプロジェクトエイリアスを対象に、設定したユーザー名にアサインされているオープンな GitLab Issue をすべて一覧化します。
2. [`instructions/loopx/gitlab-issue.md`](https://github.com/encoreshao/loop-x/blob/main/instructions/loopx/gitlab-issue.md) の段階的な判断手順に従い、それらを**一度に 1 件ずつ、決して並列にせず**処理します。
3. 各 Issue について、次のいずれか 1 つだけを行います。
  - **修正する** — 隔離された git worktree の `feature#<iid>-<slug>` / `bug#<iid>-<slug>` ブランチ上で作業し、プロジェクト自身の lint/test コマンドが通った場合にのみマージリクエストを作成します。
  - **回答する** — コード変更が不要な依頼（質問、状況確認）には GitLab コメントを投稿します。
  - **エスカレーションする** — 依頼が曖昧な場合や検証が失敗した場合は、確認を求める GitLab コメントを投稿します。
4. Issue ごとの Slack メッセージと、実行終了時のダイジェストを 1 件送信します（アサインが何もない朝も含め、毎回の実行で）。
5. [`PROGRESS.md`](https://github.com/encoreshao/loop-x/blob/main/PROGRESS.md) と `outputs/daily-review.md` を更新し、次回の実行とあなたが何が起きたかを把握できるようにします。

実行をまたいで再利用できる教訓（修正パターン、落とし穴）は、`loopx memory add` によって Issue ごとに markdown のタスクメモリファイルとして記録されます（この形式以前に記録されたエントリは引き続き `loopx memory` 経由で読み込まれます）。これにより、後の実行は前回より賢い状態から始まります。

2 つ目の独立したループ（`loopx run topic-loop`）は、GitLab の代わりに Web 全般の任意のトピックを監視します。詳しくは [`docs/tasks/topic-monitor-loop.md`](https://github.com/encoreshao/loop-x/blob/main/docs/tasks/topic-monitor-loop.md) を参照してください。

3 つ目のループ（`loopx run inbox-triage-loop`）は Gmail と Outlook の受信トレイをトリアージします。新しい未読メッセージをそれぞれ `Loop/*` ラベルに分類し、緊急のものにはスレッド形式の返信を下書き（送信はしません）し、Slack ダイジェストとダッシュボードの **Loops → Inbox Triage** ページで報告します。詳しくは [`docs/tasks/inbox-triage-loop.md`](https://github.com/encoreshao/loop-x/blob/main/docs/tasks/inbox-triage-loop.md) を参照してください。

## ループ

`config/loops.json.template` には 7 つのループが同梱されています。それぞれダッシュボードの **Loops** に専用ページがあり、`docs/tasks/` に個別の仕様があります。スケジュールはそのページで編集でき、下記の既定値はテンプレートのものです。

| ループ | 内容 | 必要なもの | 既定のスケジュール | LoopX の外への書き込み |
| --- | --- | --- | --- | --- |
| GitLab issues | 割り当てられた Issue を処理：修正・回答・エスカレーション | GitLab 設定（`~/.gitlab/config.json`） | 平日 10:00 | ブランチとマージリクエスト（マージはしない）、Issue コメント、Slack |
| Topic monitor | 指定トピックをウェブで調査し、毎日ブリーフィングを送信 | トピック（`topics.json`） | 毎日 10:00 | Slack ダイジェスト |
| Inbox triage | 新着メールにラベルを付け、緊急メールへの返信を下書き（既定では無効） | メールボックス（`mail` ケイパビリティ） | 平日 09:00 | メールのラベルと下書き（送信はしない） |
| Daily Digest | 朝の1通のまとめ：ToDo、担当 Issue、レビュー待ちの MR、今日の会議、昨日の LoopX の作業（既定では無効） | `issues` コネクタ（カレンダーは任意） | 平日 09:30 | 通知のみ |
| MR Review | あなたがレビュアーのマージリクエストを事前レビュー（既定では無効） | `merge_requests` コネクタ（GitLab） | 2 時間ごと | GitLab のドラフトノートのみ。公開・承認・通常ノートの投稿は一切しない |
| Pipeline Doctor | 追跡中のプロジェクトと自分の MR の失敗した CI パイプラインを診断し、繰り返す失敗を指摘（既定では無効） | `pipelines` コネクタ（GitLab） | 毎時 | 通知のみ |
| RSS Watch | フィードの新着エントリを関心に合わせてランク付けし、短いダイジェストを送信（既定では無効） | `feed` コネクタ（RSS） | 毎日 08:00 | 通知のみ |
| Meeting Prep | 各会議の前に準備メモを送信：議題、リンクされた GitLab の作業、参加者との最近のメール、前回からのフォローアップ（既定では無効） | `calendar` コネクタ（Google カレンダー）、任意で GitLab とメールボックス | 15 分ごと | 通知のみ |
| Release Notes | 追跡中のプロジェクトに新しいタグが付くと、前回のタグ以降にマージされた MR からリリースノートを作成（既定では無効） | `merge_requests` コネクタ（GitLab） | 1 時間ごと | ローカルの Markdown ファイル + 通知 |
| Stale Work Sweeper | 毎週月曜日、動きの止まった GitLab のイシューと MR、あなたのレビュー待ちを一覧にします。モデル呼び出しなし（既定では無効） | `issues` コネクタ（GitLab） | 毎週月曜 09:00 | 通知のみ |

後ろの 4 つは LoopKit プラグイン（`crates/core/src/loopkit.rs`、`crates/core/src/loop_plugins/`）です。モデルはツールも MCP サーバーも持たない密閉状態で実行され、項目ごとに分離されるため 1 件の失敗で実行全体が止まらず、通知はループの **Notify via** コネクタ経由で送られます。詳しくは [`docs/architecture.md`](https://github.com/encoreshao/loop-x/blob/main/docs/architecture.md#loopkit) を参照してください。

## 必要要件

- macOS（スケジュールとダッシュボードはどちらも `launchd` エージェントとして動作します）
- `git` 2.42+（worktree、push-options）
- GitLab アカウントと、追跡したいプロジェクト用のパーソナルアクセストークン
- （任意）実行通知用の Slack incoming webhook
- `[encore-skills](https://github.com/encoreshao/encore-skills)` の `[gitlab-config](https://github.com/encoreshao/encore-skills/tree/main/skills/gitlab-config)` スキル — このループ唯一の外部依存で、`setup.sh` によって `~/.encore-skills` にデプロイされます。実際にインストールされているかは、ダッシュボードの **Settings → Skills** ページでいつでも確認できます。
- （ソースからビルドする場合のみ）`rust-toolchain.toml` で固定された Rust ツールチェーン



## クイックスタート

**新: `loopx` バイナリをインストール（クローン不要）。** 最新の GitHub Release からお使いの Mac 用のビルド済み `loopx` をダウンロードして SHA-256 を検証し、`~/.loopx/bin/loopx` に配置して、テンプレートから `projects.json`/`topics.json`/`loops.json` を作成します:

```bash
curl -fsSL https://raw.githubusercontent.com/encoreshao/loop-x/main/bin/scripts/install-loopx.sh | bash
curl -fsSL https://raw.githubusercontent.com/encoreshao/loop-x/main/bin/scripts/install-loopx.sh | bash -s -- --upgrade   # later
```

後で更新するには `--upgrade` を付けます。設定はそのまま、プログラムだけを置き換え、ロード済みの launchd エージェントを再起動します。新規インストールでダッシュボードのエージェントも起動するには `--load-agents` を付けます。Homebrew なら `brew install encoreshao/tap/loopx`（続けて `brew services start loopx`）、または Release の DMG から署名済みの `LoopX.app` をインストールできます。初回起動のチェック（AI CLI・認証情報・設定）は `loopx doctor`（アプリ用は `--json`）。アンインストール（どちらのモードも）: `bin/scripts/uninstall-loopx.sh --project-dir ~/.loopx`（`--keep-config`、`--remove-app`）。リリース手順は [`docs/RELEASING.md`](docs/RELEASING.md)。

**すでに Claude Code で作業中ですか？** コマンドを自分で実行する代わりに、次を貼り付けてください。

> [https://github.com/encoreshao/loop-x](https://github.com/encoreshao/loop-x) をセットアップしてください。オンラインインストーラー
> （`curl -fsSL https://raw.githubusercontent.com/encoreshao/loop-x/main/bin/scripts/install-loopx.sh | bash`）を実行し、
> その後、`~/.loopx/projects.json` に私の GitLab プロジェクトを、ダッシュボードから私の GitLab トークンを追加する（ファイルではなく macOS キーチェーンに保存される）のを手伝ってください。

`gitlab-config` スキル（「必要要件」を参照）は、ダッシュボードの **Settings → Skills** ページからインストールできます（`bin/scripts/setup.sh` を実行します）。このスクリプトを手動で実行しても構いません。

### ソースからビルド

```bash
cargo build --release -p loopx                        # -> target/release/loopx（ツールチェーンは rust-toolchain.toml で固定）
bin/scripts/build_loopx_app.sh target/release/loopx   # -> dist/LoopX.app（そのバイナリを包む Swift アプリ。--install で /Applications にコピー）
```

`LoopX.app`（ソースは [`macos/LoopX`](https://github.com/encoreshao/loop-x/tree/main/macos/LoopX)）は `loopx` バイナリを内蔵し、アプリ終了後もバックエンドが動き続けるようバックグラウンドエージェント（`com.hermes.loopx.backend`）として登録します。すでに `loopx serve` が動作中の場合（`loopx.lock` を参照）は、そちらに接続します。ビルドの詳細: [`docs/building.md`](https://github.com/encoreshao/loop-x/blob/main/docs/building.md)。

**アップデート。** アプリは LoopX メニューの「Check for Updates…」で更新できます（0.25.0 より後のバージョン）。バイナリは `brew upgrade loopx` または `install-loopx.sh --upgrade` で更新します。このチェックアウトが `origin` より遅れている場合、ダッシュボードは引き続き *Update available* の通知を表示しますが、自分でアップグレードすることはありません。pull して手動で再ビルドしてください。

### アンインストール

```bash
bin/scripts/uninstall-loopx.sh --keep-config   # すべて削除するには --keep-config を外します
```

インストールの `launchd` エージェントを削除し、実行中のバックエンドを停止（`loopx.lock`）し、`loop-engineering.*` のキーチェーン項目とインストールディレクトリ（既定は `~/.loopx`。別の場所は `--project-dir` で指定）を削除します。`--keep-config` は `projects.json`・`topics.json`・`loops.json`・`ai_cli.json` を残し、`--remove-app` は `LoopX.app` も削除し、`--keep-keychain` はキーチェーンに触れません。再実行しても安全です。Homebrew でインストールした場合は `brew uninstall loopx` で仕上げてください。


## ディレクトリ構成

デフォルトのインストールパスを使うと、すべてが 1 つのフォルダ配下に置かれます。

```
~/.loopx/            # インストールディレクトリ（loopx バイナリ、設定、実行状態）
├── bin/loopx                   # loopx バイナリ（install-loopx.sh）
├── projects.json                # your config: GitLab projects to track  ┐
├── topics.json                  # your config: topics to monitor         │
├── loops.json                   # your config: scheduled-loop registry   ├─ あなたのもの
├── instructions.md              # your free-text instructions            │
├── connectors.json              # your config: connector accounts        │
├── ai_cli.json                  # your config: Claude Code vs Codex CLI   ┘
├── loop_scheduler_state.json    # managed automatically, not hand-edited
├── PROGRESS.md                  # live run state, updated every run
├── outputs/                     # ← generated docs & run history live here (gitignored)
│   ├── daily-review.md          #   latest GitLab-issue-loop report
│   ├── connectors/test-results.json  #   last Test result per connector account
│   ├── messages.json             #   Dashboard → Activity message thread
│   ├── status.json               #   GitLab loop's current/last run status
│   ├── status/<loop_name>.json   #   every other registered loop's current/last run status
│   └── history/<date>.{md,log}   #   every past run's report + log
└── worktrees/                    # ← per-issue git worktrees for tracked projects (gitignored)
    └── <project>-issue-<iid>/    #   that project's own checkout, on branch feature#<iid>-<slug>
```

`projects.json`、`topics.json`、`loops.json`、`instructions.md`、`ai_cli.json` は、このリポジトリをどこにチェックアウトしたかに関係なく、常に `~/.loopx/…` に解決されます。`projects.json` の初期化時の `worktree_root` も `~/.loopx/worktrees` がデフォルトです。

さらに 2 つの設定ファイル `~/.gitlab/config.json` と `~/.slack/config.json` は、このツリーの完全に外側にあり、手動ではなくダッシュボードの **Loops → GitLab Issues → Projects** ページと **Notifications** ページから編集できます。

## 設定


| ファイル                              | 内容                                                                                                                                                                                                                    | 管理方法                                                                                                                                                                      |
| ------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `~/.loopx/projects.json`   | 追跡するプロジェクト、そのローカルチェックアウトのパス、ターゲットブランチ、worktree を使うかどうか、任意の install/lint/test コマンドのヒント、GitLab ユーザー名、worktree の作業ディレクトリ（`worktree_root`、デフォルトは `~/.loopx/worktrees`） | ダッシュボードの **Loops → GitLab Issues → Projects** ページの Project aliases 各行にある Track スイッチ、または [`config/projects.json.template`](https://github.com/encoreshao/loop-x/blob/main/config/projects.json.template) を手動でコピー、または `install-loopx.sh` に任せる |
| ↳ プロジェクトごとの `instance`（任意） | 1 つのプロジェクトについてトップレベルの `gitlab_instance` を上書きします。プロジェクトが複数の GitLab インスタンスにまたがる場合に設定します。省略時は `gitlab_instance` が使われます。                               | 同じファイルの各プロジェクトエントリ — テンプレートの `harbor` の例を参照                                                                                                     |
| `~/.loopx/topics.json`     | 監視するトピックと、それぞれで注目に値するものの基準（トピックモニターループのみ）                                                                                                                                      | [`config/topics.json.template`](https://github.com/encoreshao/loop-x/blob/main/config/topics.json.template) を手動でコピー、または `install-loopx.sh` に任せる                                                                |
| `~/.loopx/inboxes.json`    | トリアージするメールボックス（プロバイダー、アカウント、カテゴリ、VIP/除外する送信者、Slack バンドル）と、共有のデフォルトカテゴリセット（Inbox Triage ループのみ）                                                    | ダッシュボードの **Loops → Inbox Triage → Setup** ページ（`/inbox/setup`）、または `install-loopx.sh` に [`config/inboxes.json.template`](https://github.com/encoreshao/loop-x/blob/main/config/inboxes.json.template) から雛形を作成させる               |
| `~/.loopx/mail_oauth.json` | Gmail/Outlook OAuth アプリ自体のクライアント ID（Google の場合はクライアントシークレットも）— メールボックスごとの認証情報ではなく、一度きりのアプリ登録手順                                                            | ダッシュボードの **Loops → Inbox Triage → Setup** ページ                                                                                                                                              |
| `~/.loopx/loops.json`      | スケジュールされたループのレジストリ：各エントリの名前、スケジュール（曜日/時/分）、エントリポイントモジュール、タイムアウト、ループごとの設定項目 — `loopx loop list` が読み込み、`loopx scheduler` がポーリング | [`config/loops.json.template`](https://github.com/encoreshao/loop-x/blob/main/config/loops.json.template) を手動でコピー、または `install-loopx.sh` に任せる                                                                  |
| `~/.loopx/loop_scheduler_state.json` | ループごとの最終試行日。スケジューラーが同じループを 1 日に 2 回実行しないようにするためのもので、手動で編集するものではありません                                                                               | `loopx scheduler` が自動で書き込みます。`install-loopx.sh` が登録済みの全ループについて今日の日付で初期化するため、スケジューラーを有効にしても即座に実行が走ることはありません |
| `~/.loopx/instructions.md` | 自由記述の独自指示。毎回の実行開始時にループが読み込みます                                                                                                                                                              | ダッシュボードの **Settings** ページの Instructions タブ                                                                                                                     |
| `~/.loopx/ai_cli.json`     | `loopx run` が登録済みの全ループで呼び出す AI CLI（Claude Code または Codex CLI）。デフォルトは `claude`                                                                                                           | ダッシュボードの **Settings** ページの AI CLI タブ、または `install-loopx.sh` に任せる                                                                                                    |
| `~/.gitlab/config.json`               | GitLab インスタンスの URL、プロジェクトエイリアス → プロジェクト ID の対応、各トークンの代わりの `keychain:` 参照                                                                                            | ダッシュボードの **Loops → GitLab Issues → Projects** ページ                                                                                                                                            |
| `~/.slack/config.json`                | Slack incoming webhook への `keychain:` 参照（およびバンドルごとの上書き）                                                                                                                                                              | ダッシュボードの **Settings** ページの Notifications タブ（デフォルトの webhook）/ **Loops → GitLab Issues → Projects** ページの Access bundles セクション（バンドルごとの上書き）                              |


`loopx config` が `projects.json` を読む唯一のコードです。ターミナルから設定を確認するのに使えます。

```bash
loopx project list                   # 設定済みのすべてのプロジェクトエイリアス
loopx project get <alias>        # そのエイリアスの完全な設定（解決済みの GitLab インスタンスを含む）
loopx config get assignee               # 追跡している GitLab ユーザー名
loopx config get worktree-root          # issue ごとの worktree が作られる場所
```

`~/.loopx/projects.json` がまだ存在しない場合、それを必要とするコマンドはその旨のメッセージとともにすぐに失敗します。パスを黙って推測することはありません。ダッシュボードの **Loops → GitLab Issues → Projects** ページからプロジェクトを保存するか、`config/projects.json.template` をコピーしてください。

注: このディレクトリは以前 `~/.loop-engineering` でした。最初の `loopx` 実行（または `install-loopx.sh`）が既存のディレクトリを `~/.loopx` へ移動し、旧名のシンボリックリンクを残すため、設定や launchd plist に書かれた既存のパスはそのまま使えます。別のディレクトリを使うには `LOOP_ENGINEERING_HOME` を設定してください。

**Access bundles** — プロジェクトごとのトークン/webhook の上書き

ほとんどのプロジェクトは、GitLab インスタンスのデフォルトトークンをそのまま使います。**access bundle** は名前付きの上書き設定で、独自の `{instance, token}` の組と任意の Slack webhook を持ちます。インスタンスのデフォルトトークンでは必要なアクセス権がない、まれなプロジェクト向けです。

バンドルはダッシュボードの **Loops → GitLab Issues → Projects** ページにある専用の「Access bundles」セクションで管理します。

- **バンドルを追加する**：名前を付け、認証先の GitLab インスタンスを選び、トークンを貼り付け、必要に応じて Slack webhook の URL も入力します。
- **プロジェクトにバンドルを割り当てる**：プロジェクトエイリアスの行を編集し、**Bundle** ドロップダウンからバンドルを選びます。デフォルトは「(use instance default)」です。
- いずれかのプロジェクトエイリアスがまだ参照している間は、バンドルを削除することも、そのインスタンスを変更することもできません。
- バンドルを削除すると、Slack webhook の上書きが設定されていた場合はそれも消去されます。

バンドルは `~/.gitlab/config.json` の `bundles` キーに保存され、webhook の上書きが設定されている場合は `~/.slack/config.json` の `bundle_webhooks` キーにも保存されます。両者はバンドル名だけで結び付けられます。

## 実行方法

スケジュールに任せる前に動作を確認するため、まず**手動で**一度実行します。

```bash
loopx run issue-loop   # the daily GitLab issue loop
loopx run topic-loop    # the topic monitor loop
```

どちらも `outputs/history/` にログを出力し、さらに `claude` CLI の各呼び出しの出力を `logs/loop-engineering.log` に追記します（ダッシュボードの **Runs → Logs** ページで閲覧できます）。また、ターミナルを使わずにダッシュボードの **Run now** ボタン（Dashboard → Overview）から GitLab ループを起動することもできます。

**スケジュール実行**は次の 3 通りです。

- LoopX アプリ内蔵のスケジューラー: アプリを開いていて **Settings → Run scheduled loops while LoopX is open** がオンの間、15 分ごとに `loopx scheduler` を実行します。
- launchd エージェント: `install-loopx.sh` が [`launchd/loopx/`](https://github.com/encoreshao/loop-x/tree/main/launchd/loopx) のテンプレートを一度だけ `<インストール先>/launchd/` にレンダリングします。ダッシュボードの **Settings → Daemons** ページ（各エージェントが現在ロードされているかと PID も表示）からワンクリックで、または `launchctl load -w` で手動でロードします。
- あるいは、自前のスケジューラーから `loopx scheduler` を実行します。

| エージェント                             | 実行内容                                                                                                                                         |
| ---------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------|
| `com.hermes.loop-engineering`           | `loopx scheduler`。毎分（`StartInterval`）、実行時刻になったループをキューに入れ、ワーカーが 1 つずつ実行します。、`~/.loopx/loops.json` に登録されたループのうち実行時刻になったものを実行します |
| `com.hermes.loop-engineering-dashboard` | Web ダッシュボード（`loopx serve`）。常時稼働（`RunAtLoad` + `KeepAlive`）                                                                          |
| `com.hermes.loopx.backend`              | `LoopX.app` に同梱のバックエンド。アプリ自身が登録します（このリポジトリのテンプレートではありません）                                          |

どのループをいつ実行するかはコードではなく設定です。ループを追加したり実行時刻を変えたりするには `~/.loopx/loops.json`（[`config/loops.json.template`](https://github.com/encoreshao/loop-x/blob/main/config/loops.json.template) を参照）を編集します。ループの追加には新しい plist ではなく `loops.json` の新しいエントリが必要です。**Settings → Daemons** ページのエージェントごとのスケジュールエディターは plist 自身の `StartCalendarInterval` にのみ適用されますが、`com.hermes.loop-engineering` はそれを持ちません（固定の `StartInterval` で 15 分ごとにポーリングし、実際にどのループが実行時刻かは `loops.json` に任せます）。ループ自体のスケジュールは **Loops** ページか `loops.json` の手動編集で変更します。


## ダッシュボード

localhost 専用の Web UI（サーバーサイドレンダリング、JS フレームワークなし）で、`loopx serve` が提供します。単一の Rust バイナリで、Mac アプリが使う API も兼ねます。`loopx serve --port N` でポートを指定します（既定は `8420`、`--port 0` で空きポートを自動選択）。`install-loopx.sh` は、常時稼働の `launchd` エージェントを初めてレンダリングするときに `48420`〜`48620` からランダムなポートを選びます（`--port` で上書き可能で、後の `--upgrade` で選び直されることはありません）。既存のインストールが実際に使っているポートは、インストールディレクトリ内の `launchd/com.hermes.loop-engineering-dashboard.plist` で確認してください。


| サイドバー項目 | 表示内容 |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Dashboard** (`/`) | ビュー：Overview — 現在/前回の実行状況、ライブの進捗インジケーター、Run now ボタン; Activity — ループとのメッセージスレッドと、専用のライブ進捗インジケーター。ここに GitLab Issue のリンクを貼り付けると、誰にアサインされているかに関係なく、その Issue 1 件をループに即座に処理させられます。 |
| **Loops** (`/loops`) | アクティブなループと利用可能なループを分けて表示するカタログ。表示中の各ループは、サイドバーの **Loops** 配下にも子リンクとして並びます（Inbox Triage は無効かつ一度も実行されていない間はそこに表示されません） |
| — **GitLab Issues** (`/loops/issue-loop`) | ビュー：Live — 現在アサインされている Issue とオープンな MR をライブで取得して表示; Projects — `~/.gitlab/config.json`（インスタンス、プロジェクトエイリアス、access bundles）と `~/.loopx/projects.json`（追跡するプロジェクト、ループの設定）を JSON を手動編集せずに管理 |
| — **Topic Monitor** (`/loops/topic-loop`) | ビュー：Live — 設定済みの各トピックの状況と保存済みブリーフィング; Topics — 監視するトピックの追加・編集・削除 — 設定によって Live 状況表示が煩雑にならないよう、同じページ内の別ビューに分離 |
| — **Inbox Triage** (`/loops/inbox-triage-loop`) | ビュー：Inbox Triage 自体のライブ状況（**Live**）と、メールボックスの接続・カテゴリ（**Setup**：Gmail/Outlook の接続、カテゴリ、VIP/除外する送信者、Slack バンドル） |
| **Runs** (`/runs`) | ビュー：Loop Runs — `outputs/loop-runs/` 配下に記録されたすべての実行（処理した Issue またはトピックごとに 1 件）を新しい順に表示 — 読み取り専用。概要ストリップには総実行数、成功/エスカレーション率、平均コスト、実験的な Loop Efficiency Score を表示; History — 過去の各実行のレビューレポートを新しい順に表示; Logs — `logs/loop-engineering.log` の末尾 — GitLab ループ、トピックモニターループ、およびこのダッシュボード自身のチャットアシスタントにわたる、`claude` CLI の各呼び出しの出力 |
| **Insights** (`/insights`) | ビュー：Analytics — 選択した日数の範囲におけるループのパフォーマンス：Loop Health スコア、成果、品質、リスクと分類、失敗の内訳、学習の傾向; Cost — AI の利用コスト — GitLab Issue ループ自体の期間別コストと、`outputs/loop-runs/` 配下の全実行の合計コスト; Budget — 記録された各実行の最新の予算ステータスと、ループ定義別および日/週/月別の集計; Memory — プロジェクトごとに記録された実行をまたぐ教訓（GitLab Issue ごとに 1 つの markdown ファイル）と、この形式以前に記録されたもの（「Legacy learnings」の下に表示） |
| **Harness** (`/harness`) | ビュー：Audit — 各ループ定義のスコアと合否チェック |
| **Connectors** (`/connectors`) | ビュー：Accounts — 種類ごとにまとめた全コネクタアカウント。機能チップ、最後の結果を表示する Test ボタン（通知先は **Send test message**）、外部アカウントには所有ページへのリンク付き「Managed on …」バッジを表示します。Add — 種類を選んでフォームに入力します。シークレットはパスワード欄に入力し、保存後は二度と表示されません（編集時に空欄のままにすると保存済みの値が維持されます） |
| **Settings** (`/settings`) | ビュー：General — Notifications（`~/.slack/config.json` のデフォルト webhook を管理）、AI CLI（Claude Code または Codex CLI を選択し、それぞれのインストール有無をライブで確認）、Appearance（カラーモード、アクセントテーマ、自動更新間隔 — このブラウザーの `localStorage` に保存）、Instructions（毎回の実行開始時にループが読み込む自由記述の独自指示）— 1 ページ内のタブとしてまとめています (**General** ビューは Notifications / AI CLI / Appearance / Instructions のタブ（`?tab=`）に分かれています); Daemons — すべての `launchd` エージェントのロード状態、編集可能なスケジュール、有効化/無効化に加え、統合スケジューラーが実行する全ループの Registered Loops 内訳（各ループのスケジュールと前回の実行状況。`loops.json` から読み込み）; Skills — このループが依存するすべての外部スキルと、それらが実際にインストールされているか |

従来のすべての URL（`/activity`、`/gitlab`、`/topic-monitor`、`/inbox`、`/loop-runs`、`/history`、`/logs`、`/analytics`、`/cost`、`/budget`、`/memory`、`/audit`、`/settings/general`、`/daemons`、`/skills` など）は、クエリ文字列を保ったまま新しい場所へ恒久リダイレクト（301）されるため、ブックマークはそのまま使えます。


## コネクタ

コネクタは、ループが接続できるアカウントです。GitLab や GitHub のインスタンス、Slack・Telegram・チャットの Webhook、Notion ワークスペース、RSS フィード一覧、Jira や Linear のワークスペース、メールボックス、Google カレンダーなどが該当します。ダッシュボードの **System → Connectors** ページ（`/connectors`）で管理します。各タイプは*機能*（`issues`、`merge_requests`、`pipelines`、`notify`、`feed`、`mail`、`docs`、`calendar`）を宣言しており、ループは特定の製品ではなく機能を要求できます。

| タイプ | 機能 | 入力項目 | シークレット |
| --- | --- | --- | --- |
| GitLab | `issues`, `merge_requests`, `pipelines` | URL | パーソナルアクセストークン |
| GitHub | `issues`, `merge_requests`, `pipelines` | API URL（デフォルト `https://api.github.com`）、ユーザー名 | トークン |
| Slack webhook | `notify` | — | Webhook URL |
| Chat webhook | `notify` | プリセットを選択：Feishu、DingTalk、WeCom 企業微信（グループボット。個人の WeChat にはボット API がありません）、Microsoft Teams、Discord、Google Chat、Generic webhook | Webhook URL |
| Telegram ボット | `notify` | チャット ID | ボットトークン |
| RSS / Atom feeds | `feed` | フィード URL（1 行に 1 件） | — |
| Notion | `docs`（Documents と表示） | — | インテグレーショントークン |
| Jira Cloud | `issues` | サイト URL、メールアドレス | API トークン |
| Linear | `issues` | — | API キー |
| Mailbox | `mail` | 外部管理 — Inbox Triage のセットアップで管理 | — |
| Google Calendar | `calendar`（Calendar と表示） | カレンダー ID（既定は `primary`） | Google サインイン（読み取り専用、`calendar.readonly`）。リフレッシュトークンはキーチェーンに保存 |

**ギャラリーとフォーム。**

- **Add** を開くとコネクタの種類のギャラリーが表示されます。Code hosting、Chat & notifications、Work tracking、Knowledge、Feeds、Mail に分類され（Outlook は Mail にあります）、先頭の Google セクションに Gmail、Google Calendar、Google Chat が並びます。検索ボックスで絞り込めます。カードは **Settings → Appearance** で選んだアクセントカラーと各サービスのブランドカラーに合わせて表示され、チャット Webhook の各プリセットには個別の説明があります。
- 各タイルとアカウント行にはサービスのブランドロゴが付きます（インラインの Simple Icons マーク。マークのないサービス（Feishu、DingTalk、汎用 Webhook）はレターマーク）。
- チャット Webhook のタイルは上記のプリセットに展開され、それぞれに一行の説明（例：Teams の Workflows Webhook は Adaptive Cards が必要な場合があります）と、そのサービス自身のドキュメントへの **Where do I get this?** リンクが付きます。
- 追加・編集フォームは **Account** セクション（**Label** と **Connector id**。id は編集するまでラベルから自動提案されます）、**Connection** セクション（種類ごとの設定）、**Credentials** セクション（シークレット）で構成されます。
- **Google Calendar** には貼り付けるシークレットがありません。**Connect with Google**（接続後は **Reconnect**）をクリックしてサインインします。Inbox Triage のセットアップページ（Gmail タブ）で Gmail 用に設定済みの Google OAuth クライアントを再利用します（未設定の場合はフォームにそのページへのリンクが表示されます）。そのため Google Cloud には同じリダイレクト URI、`http://127.0.0.1:<port>/oauth/google/callback` が必要です。アカウント行には **Connected** / **Not connected** の表示があり、**Test** はカレンダーを読み取ります。要求するスコープは読み取り専用の `calendar.readonly` のみです。
- 必須項目には `*` が付き、それ以外は「(optional)」と表示され、入力例のプレースホルダーもあります。シークレット欄には **Show**／**Hide** の切り替えがあります。
- ボタンは **Save**、**Save and test**（保存してからプローブを実行）、**Cancel** です。保存に失敗した場合は、シークレット以外の入力値を保持したままフォームが再表示されます。

**データの保存先。** ページ上で追加したアカウントは*ネイティブ*で、シークレット以外の設定は `~/.loopx/connectors.json` に、シークレットは macOS キーチェーンのサービス `loop-engineering.connectors` に保存されます（`LOOP_ENGINEERING_HOME` が設定されている場合は `.sandbox-<hash>` が付くため、サンドボックス実行が本物のシークレットに触れることはありません）。シークレットが `connectors.json` に書き込まれることはなく、保存後に再表示されることもありません。

**外部アカウント**は、すでにそれを管理しているファイルから読み取り専用で取り込まれ、移行は行われません。GitLab インスタンスは `~/.gitlab/config.json`（id はインスタンスのエイリアス）、Slack の Webhook は `~/.slack/config.json`（`slack-default` と、バンドルごとの Webhook に対する `slack-<bundle>`）、メールボックスは `inboxes.json`（id は受信箱の名前）から取得します。編集ページへのリンク付き「Managed on …」バッジが表示され、ここから Test を実行することもできます。

**Test ボタン。** すべてのアカウントに **Test** ボタンがあります（Slack・Telegram・チャット Webhook は **Send test message**）。最後の結果は `outputs/connectors/test-results.json` に保存されます。

**ループと通知。** **Loops** では、機能を必要とするループに「Needs: …」チップが表示され、その機能を持つコネクタが存在するまで（UI でもサーバー側でも）有効化できません。`loops.json` のエントリで `"routes_notifications": true` を宣言しているループ（ランナーが `loopx notify --loop` 経由で送信するもの）には **Notify via** の選択もあり、`notify: [コネクタ id]` として保存されます。`loopx notify --loop` はそうしたループの通知をそれらのコネクタへ振り分け、`notify` が未設定の場合は従来どおりデフォルトの Slack Webhook に投稿します。組み込みの GitLab・Topic・Inbox ループはまだこれを宣言しておらず、引き続き Slack Webhook に直接投稿します。それらに既に `notify` リストがある場合、Loops では読み取り専用で表示され、**Clear** ボタンで解除できます。CLI からは `loopx notify --loop <loop> "<text>"` で試せます。ダッシュボードの AI パネルからもコネクタを一覧できます（チャットツール `connector-list`）。

## スクリプトリファレンス

展開すると全一覧を表示します


| コマンド / スクリプト | 用途                                                                                                                                                                                                                                 |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `loopx run <loop>` | 登録済みの 1 つのループを今すぐ実行します（`~/.loopx/loops.json` から検索）。`outputs/history/` にログを残し、イベントを記録し、失敗時に Slack へ通知します。`loopx run issue-loop <alias> <issue_iid>` は 1 件の issue だけを処理します。`loopx scheduler`（スケジュール実行）またはダッシュボード（オンデマンド）から呼び出されます |
| `loopx scheduler` | launchd（またはアプリ）が 15 分ごとに実行するポーリングループ。`~/.loopx/loops.json` を読み、実行時刻になった登録済みループを起動します |
| `loopx loop list`, `loopx config get ai-cli` | ループのレジストリ（`loops.json`: 名前・スケジュール・エントリポイント）と、すべてのループが呼び出す AI CLI（`claude` または `codex`、`ai_cli.json`） |
| `loopx config` | `~/.loopx/projects.json` を読み取ります（エイリアス、担当者、worktree ルート、プロジェクトごとの設定） |
| `loopx issue assigned`, `loopx issue comments` | 設定済みプロジェクト全体で、設定ユーザーに割り当てられた未解決の GitLab issue を一覧表示します。キャッシュ済み issue のうち、ループが前回確認してから新しくなったノートを検出します |
| `loopx project lesson`, `loopx memory` | GitLab キャッシュに保存された（旧形式の）プロジェクト別の教訓を読み取ります。issue ごとのタスクメモリを markdown ファイルとして読み書きします（issue ごとに 1 ファイル、プロジェクトごとに MEMORY.md インデックス） |
| `loopx topic` | トピックのレジストリ（`topics.json`）、トピックごとの 7 日間ローリング重複排除ウィンドウ、トピックモニターの実行（`loopx run topic-loop`） |
| `loopx run inbox-triage-loop`, `loopx loop list --kit` | Inbox Triage のランナー、LoopKit プラグインの実行 |
| `loopx notify`, `loopx notify --loop` | 設定済みの Slack Incoming Webhook にメッセージを投稿します。ループの通知をそのコネクタへ振り分けます |
| `loopx worktree add`, `loopx mr open` | `feature#<iid>-<slug>` / `bug#<iid>-<slug>` ブランチ上に分離された git worktree を作成（または再利用）します。issue ブランチを push して MR を開きます（`feature#*` / `bug#*` 以外は拒否） |
| `loopx gitlab`, `loopx secret`, `loopx auth` | GitLab REST ヘルパーとキャッシュ、キーチェーン内のコネクタのシークレット、Google/LinkedIn の OAuth サインイン |
| `loopx serve`, `loopx chat-tool` | ダッシュボードのバックエンドと Mac アプリの API、ダッシュボードのチャットアシスタントが実行できる唯一のコマンド |
| `loopx loop`, `loopx event`, `loopx report`, `loopx issue risk` | ループ定義（init、validate、audit、eval など）、イベント台帳とそこから作られるレポート |
| `loopx doctor`, `loopx update`, `loopx status`, `loopx message`, `loopx approval` | 初回起動時のチェック、アップデート確認、実行ステータスファイル、ダッシュボードのチャット受信箱、保留中の承認 |
| `bin/scripts/install-loopx.sh` | `loopx` バイナリのクローン不要インストーラー。この Mac 向けのリリースビルドをダウンロードして `SHA256SUMS` で検証し、設定を生成し、`launchd/loopx/*.plist.template` をレンダリングします。`--upgrade` は設定を保持してプログラムだけを置き換えます。`--load-agents`、`--skip-service`、`--release-base` |
| `bin/scripts/uninstall-loopx.sh` | どちらのモードの loopx インストールも削除します（LaunchAgents、`loopx.lock`、キーチェーン項目、`--remove-app`、`--keep-config`） |
| `bin/scripts/build_loopx_app.sh` | 指定した `loopx` バイナリを包むユニバーサルな `LoopX.app`（Swift、`macos/LoopX`）をビルドします |
| `install-loopx.sh` | `gitlab-config` スキルをインストールします（Settings → Skills のインストールボタンが実行します） |
| `bin/scripts/release_notes.sh` | リリースノート用に `CHANGELOG.md` の該当バージョンのセクションを出力します |




## 安全上の境界

固定されており、時間の経過や成功の積み重ねによって緩むことはありません（[`docs/tasks/gitlab-issue-loop.md`](https://github.com/encoreshao/loop-x/blob/main/docs/tasks/gitlab-issue-loop.md) を参照）。

- **マージリクエストを決してマージしません。** ループの仕事は「MR を作成し、検証が通っている」状態で終わります。マージは常に人間が手動で行うステップです。
- すべてのコード変更は、専用の git worktree の `feature#<iid>-<slug>` / `bug#<iid>-<slug>` ブランチ上で行われ、ターゲットブランチ上で直接行われることはありません。
- MR が作成されるのは、エージェントが記録したテスト/lint コマンドをループ自身が再実行して通り、かつ diff が Issue に関連するファイルだけに触れている場合に限られます。
- 任意のシェル実行、依存関係のアップグレード、`.env`/認証情報/SSH キーの読み取りは行いません — 使えるのは `instructions/loopx/gitlab-issue.md` の許可コマンドリストだけです。
- Issue は一度に 1 件ずつ順番に処理され、決して並列には処理されません。
- 同じ Issue で検証が失敗した場合、その実行内で再試行されることはなく、代わりに GitLab コメントでエスカレーションされます。（`verification.mode: gate` では、ループ自身がプロジェクトのチェックを再実行し、失敗出力をフィードバックとして上限付きで再試行します。テストや lint が失敗する MR は決して作成されず、`loop:needs-human` ラベルでエスカレーションされます。）

Inbox Triage ループには独自の固定された安全境界があります（[`docs/tasks/inbox-triage-loop.md`](https://github.com/encoreshao/loop-x/blob/main/docs/tasks/inbox-triage-loop.md) を参照）。

- **メールを決して送信しません。** どちらのメールプロバイダーモジュールにも送信関数はなく、取得する Outlook トークンも `Mail.Send` を含まないスコープになっています。送信はコードレベルだけでなく、トークンレベルで不可能です。
- **アーカイブ、削除、移動、既読状態の変更を決して行いません。** メールボックスへの書き込みは、`Loop/*` ラベル/カテゴリの作成とその適用、そしてメールボックス自身の下書きフォルダに残す返信下書きの作成だけです。
- **適用されるのは `Loop/*` ラベルだけです。** カテゴリラベルは、デフォルトでもカスタムでも、すべて `Loop/` で始まる必要があります。そうでなければ `inboxes.json` は読み込み時に拒否されるため、手動編集された `TRASH` や `UNREAD` のようなシステムラベルが実際のメールに適用されることはありません。
- **メッセージ本文は決して永続化されません。** 本文はメモリ上と、受信トレイごとの `claude -p` 呼び出し（加えて最大 1 回の再試行）のプロンプト内にのみ存在し、セッションのトランスクリプトは残りません。`outputs/`、ログ、ステータス、Slack ダイジェストに書き込まれることはなく、これらが受け取るのは送信者、件名、カテゴリ、AI による短い理由、下書きへのリンクだけです。AI が書いた返信の下書きは、メールボックス自身の下書きフォルダにのみ保存されます。
- **Inbox Triage には Claude CLI が必要です。** Codex は常にモデルにシェルを与え、プロンプトを `~/.codex/sessions/` 配下に記録するため、Codex を選択していると、**Settings** で AI CLI を Claude に戻すまで、メールを読む前の段階ですべての受信トレイが失敗します。
- **リフレッシュトークンは macOS キーチェーンにのみ保存されます。** トークンを stdin で渡す `security -i` で書き込まれ、平文でディスクに置かれることも、プロセスの argv に現れることもありません。



## テスト

```bash
cargo test --workspace
cargo build -p loopx && LOOPX_BIN=target/debug/loopx python3 -m pytest tests/
```

Rust のユニットテストはコードの隣にあります。`pytest` スイートはビルド済みの `loopx` バイナリだけをブラックボックスとして動かし（CLI コントラクト、エンドツーエンド実行、インストーラー、パッケージング）、可能な限りモックではなく実際のサブプロセスや一時ディレクトリを使います。`tests/golden_ui/` には全ダッシュボードページの 4 言語分のレンダリング済み HTML があり、`cargo test` がバイト単位で比較します。

`loop eval` はスクリプト評価ケースを実行し（無料）、`outputs/evals/last.json` を書き出します。`loop eval --golden [--budget-usd N] [--case NAME]` は合成フィクスチャリポジトリ上で実際のエージェントを実行し（有料：予算の既定は 10 USD で、使い切ると新しいケースは開始されません）、`outputs/evals/golden-last.json` を書き出します。どちらの結果も Harness → Evals に表示されます。`loop ledger backfill` は過去の `result.json` からレジャーのレコードを再構築します。

## プロジェクトドキュメント


| ドキュメント                                                           | 用途                                                                                                   |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| [`docs/architecture.md`](https://github.com/encoreshao/loop-x/blob/main/docs/architecture.md)                         | V2 ランタイムのアーキテクチャ：`LoopDefinition`/`LoopState`/`LoopRuntime`、検証/予算/ポリシー、可観測性、CLI — 個々のループの仕様ではなく全体の地図 |
| [`TASK.md`](https://github.com/encoreshao/loop-x/blob/main/TASK.md)                                                   | このリポジトリが実行するすべてのスケジュールタスクの索引。それぞれ `docs/tasks/` 配下の仕様を指しています |
| [`docs/tasks/gitlab-issue-loop.md`](https://github.com/encoreshao/loop-x/blob/main/docs/tasks/gitlab-issue-loop.md)   | GitLab Issue ループの人間向け仕様：目的、範囲、安全上の境界                                            |
| [`docs/tasks/topic-monitor-loop.md`](https://github.com/encoreshao/loop-x/blob/main/docs/tasks/topic-monitor-loop.md) | トピックモニターループの人間向け仕様：目的、範囲、安全上の境界                                         |
| [`instructions/loopx/gitlab-issue.md`](https://github.com/encoreshao/loop-x/blob/main/instructions/loopx/gitlab-issue.md)                         | GitLab Issue ループ自身が毎回の実行で従う段階的な手順                                                  |
| [`instructions/loopx/topic-monitor.md`](https://github.com/encoreshao/loop-x/blob/main/instructions/loopx/topic-monitor.md)       | トピックモニターループ自身が毎回の実行で従う段階的な手順                                               |
| [`PROGRESS.md`](https://github.com/encoreshao/loop-x/blob/main/PROGRESS.md)                                           | ループが毎回の実行で読み込み・更新するライブ状態 — 前回の実行の概要、未解決のエスカレーション、下された判断 |
| [`docs/troubleshooting/crash-looping-launchd-agent.md`](https://github.com/encoreshao/loop-x/blob/main/docs/troubleshooting/crash-looping-launchd-agent.md) | クラッシュループに陥ってログを溢れさせている `com.hermes.loop-engineering*` launchd エージェントの診断と修正 |




## ライセンス

[MIT](https://github.com/encoreshao/loop-x/blob/main/LICENSE) — 詳しくは [`LICENSE`](https://github.com/encoreshao/loop-x/blob/main/LICENSE) ファイルを参照してください。
