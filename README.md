# LabDeck — 研究室装置予約

希望日と利用時間から研究室の共用装置を探して予約する日本語の Web アプリです。`laravel-rust 0.1.1` の認証、ORM、Workflow、通知、スケジューラを使い、予約・承認・通知履歴を1つの SQLite ファイルに保存します。

![予約ダッシュボード](docs/dashboard.webp)

## 起動

Rust 1.99 以降と C コンパイラが必要です。リポジトリのルートで実行します。

```sh
cargo run --locked
```

ブラウザで <http://localhost:3000> を開き、「はじめての方は利用者登録」からメンバーを作成してください。初回起動時に `data/lab.sqlite3` を作成し、装置6台と当日から3日分のサンプル予約を登録します。データは次回起動時にも引き継がれます。フロントエンドはバイナリに同梱され、Docker、Node.js、外部 DB のセットアップは不要です。

## 使い方

- **空き枠を探す**で利用日・所要時間を選び、必要に応じて装置と開始時刻を絞り込みます。予約可能な連続枠が先に並びます。満枠なら、他の利用者の予約に含まれる希望時間だけをキャンセル待ちに登録できます。要承認の装置は検索結果から申請でき、承認後は申請画面から装置の空きを確認できます。
- **ダッシュボード**で装置数、待機中の台数、当日の予約数と点検台数を確認できます。待機・使用中は予約時刻から算出します。
- **予約スケジュール**で日付を送り、空き枠をクリックして予約します。利用時間は日本時間の 08:00〜20:00、30分単位です。隣接する予約を登録できます。点検中の装置、重複する時間帯、過去の開始時刻は予約できません。
- **装置カタログ**と**空き枠を探す**は検索条件を共有します。正式名称、管理番号、用途、仕様、略称や読みから探せます。「ＨＰＬＣ」「液クロ」「えきくろ」は同じ装置に該当します。設置場所・カテゴリ・予約可能・お気に入りで絞り込めます。
- 比べたい装置を2〜3台選び、「比較を見る」で用途・仕様・部屋・利用条件・指定日時の最初の空き枠を横に並べます。比較表からその時間を予約できます。ブックマークで保存した装置は利用者別に SQLite に保存され、次回はホームの「お気に入りの空き枠を見る」から探せます。
- **自分の予約**で、開始前の予約の日時・装置・利用目的を変更したり、取り消したりできます。確定後は日時と設置場所を確認できます。予約詳細の「カレンダーに保存」で、その時点の予約内容を iCalendar ファイルに書き出せます。変更先が既に埋まっている場合、元の予約が維持されます。

## メンバーと管理者を試す

1. 登録したメールアドレス・パスワードでログインし、予約を作成します。別端末から同じアカウントでログインすると「自分の予約」に同じ予約が表示されます。
2. 別のメンバーはタイムラインの予約者名・利用目的を閲覧できます。開始前の予約を変更・取消できるのは作成者です。
3. 管理者にする登録済みアカウントを確認し、サーバーと同じ作業ディレクトリと `LAB_DB` で次のコマンドを実行します。メールアドレスを実際の値に置き換えてください。

   ```sh
   cargo run --locked -- promote member@example.org
   ```

4. 画面を再読み込みし、装置カタログで装置詳細を開きます。「点検を開始」「点検を終了」で受付状態を変更できます。点検開始時に登録済みの予約は保持されます。

ユーザー登録は公開で、初期権限は全員メンバーです。初期管理者や共通パスワードは用意していません。旧バージョンの予約は起動時に保持されます。以前使ったブラウザでログインし、右上のアカウント画面から「旧予約を引き継ぐ」を選ぶと、そのブラウザキーに属する予約をまとめて移行します。

## このアプリで使っている Laravel for Rust の機能

| 試す操作 | フレームワークの機能 | 実装 |
| --- | --- | --- |
| 利用者登録・ログイン・保持・ログアウト | SQLite に接続した `UserProvider`、`Auth::attempt`、セッションガード、bcrypt | [accounts.rs](src/accounts.rs) |
| ログイン必須の API、本人の予約管理、管理者の点検操作 | `Authenticate`、`Authenticated<User>`、予約と装置管理の `#[policy]` | [main.rs](src/main.rs)、[accounts.rs](src/accounts.rs) |
| フォーム入力、パスワード変更 | `Valid<T>` / `Validate`、`current_password`、`Auth::update_password` | [accounts.rs](src/accounts.rs) |
| CSRF 対策・ログイン試行制限 | `web` ミドルウェアグループ、セッションの CSRF トークン、`Throttle` | [main.rs](src/main.rs) |
| 確認メール、パスワードを忘れた場合の再設定 | `MustVerifyEmail`、署名付きリンク、`Passwords`、MiniJinja のメールテンプレート、同期キュー | [identity.rs](src/identity.rs) |
| Google・GitHub・Microsoft でログイン | `auth::social` のリダイレクトとコールバック、外部 ID とユーザーの対応表 | [identity.rs](src/identity.rs) |
| キャンセル待ちの繰り上げとアプリ内通知 | Events → 同期 Queue ジョブ → Notifications のカスタムチャネル | [operations.rs](src/operations.rs)、[background.rs](src/background.rs) |
| 講習修了の認定・例外申請・審査 | 装置責任者の Policy、SQLite に保存する Workflow の `step`・`wait_for`・`resume` | [operations.rs](src/operations.rs)、[background.rs](src/background.rs) |
| 別の利用者の予約を画面に反映 | HTTP EventStream（SSE）、または Broadcasting と Reverb | [background.rs](src/background.rs)、[operations.js](public/operations.js) |
| 装置別の月次集計・CSV・定期出力 | Query Builder の集計、カスタム Console コマンド、Ticks、Scheduler | [reports.rs](src/reports.rs)、[main.rs](src/main.rs) |
| 予約・装置・利用者の関連とスキーマ更新 | `#[model]`、`HasMany`、`BelongsTo`、関連の一括読み込み、SQLite マイグレーション | [models.rs](src/models.rs)、[migrations](database/migrations) |
| 予約・キャンセル待ち・申請の排他制御 | Laravel の接続プールから取り出した SQLx 接続（`acquire`）で `BEGIN IMMEDIATE` | [store.rs](src/store.rs)、[operations.rs](src/operations.rs)、[background.rs](src/background.rs) |
| 初回起動時のサンプルデータ、管理者への昇格 | `#[seeder]` と `migrate --seed`、カスタム Console コマンド | [store.rs](src/store.rs)、[accounts.rs](src/accounts.rs) |

### 2人でキャンセル待ちを試す

1. メンバーAが「高速冷却遠心機」に将来の予約を作ります。別のブラウザでメンバーBとしてログインし、同じ日のタイムラインでAの予約を選び、「キャンセル待ちに登録」から目的を入力します。
2. Bが「キャンセル待ち」を開いたまま、Aが「自分の予約」から取り消します。Bの画面に優先枠と通知が届きます。「予約を確定」を押すとBの予約になります。
3. 優先枠の有効期間は15分間で、利用開始時刻が先に来ればそこで終了します。同じ時間帯を希望している次の利用者には、辞退・期限切れの後に登録順で案内します。点検中の装置は新規の案内と確定を停止します。

予約の変更・取消、順番の繰り上げ、優先枠の確保には SQLite の書き込みトランザクションを使います。案内通知は同じトランザクションの中で送信待ちテーブルに記録し、Laravel のジョブが利用者の受信箱に届けます。

### 顕微鏡の利用申請を試す

「利用申請・承認」で装置と申請の種類を選びます。**講習修了の認定**は承認された装置の各利用日、**例外利用**は指定した1日が対象です。管理者は装置詳細の「装置責任者を設定」から、登録済みの利用者にその装置の審査を任せられます。担当者または管理者が承認・却下すると、申請者の画面と通知に結果が反映されます。自分の申請は別の審査者が担当します。

審査待ちの Workflow は SQLite に保存します。申請後にサーバーを再起動しても、同じ申請を審査して予約に進めます。

### 月次レポートと CLI

「月次レポート」で対象月を選ぶと、予約が0件の装置を含む全台の予約件数・予約時間を確認でき、CSV をダウンロードできます。集計には予約の開始・終了時刻を使います。CLI は同じ集計を UTF-8 BOM 付き CSV に保存します。

```sh
cargo run --locked -- lab:report 2026-12
cargo run --locked -- schedule:list
cargo run --locked -- migrate:status
cargo run --locked -- workflow:list
```

既定の保存先は `data/lab.reports/YYYY-MM.csv` です。Web サーバーの起動時と稼働中は毎時、前月分が未作成なら保存します。Laravel Scheduler にも毎月1日 09:05 JST の出力処理を登録しており、`schedule:work` から実行できます。旧版の DB は初回起動時にマイグレーションされます。

### Reverb の WebSocket 配信を試す

通常の起動では SSE で更新が届きます。Reverb を試す場合は、次の環境を設定したシェルで両方のプロセスを起動します。配信する内容は変更番号で、画面のデータは各利用者のログインセッションで再取得します。

```sh
export BROADCAST_CONNECTION=reverb
export REVERB_APP_ID=labdeck REVERB_APP_KEY=labdeck-local
export REVERB_APP_SECRET="$(openssl rand -hex 32)"
export REVERB_HOST=127.0.0.1 REVERB_PORT=8080 REVERB_SCHEME=http
export REVERB_SERVER_HOST=127.0.0.1 REVERB_SERVER_PORT=8080
export LAB_REVERB_WS_URL=ws://127.0.0.1:8080

cargo build --locked
target/debug/labdeck reverb:start &
target/debug/labdeck
```

別々のブラウザでスケジュールを開き、一方で予約するともう一方に反映されます。WebSocket が切断された場合、画面は SSE で更新を受け取ります。

### メールを試す

基本の予約操作にはメール設定は不要です。メール機能は `LAB_MAIL_ENABLED=1` で有効になります。開発中にローカルだけで試すには、次の設定で起動してください。

```sh
LAB_MAIL_ENABLED=1 MAIL_MAILER=log APP_URL=http://localhost:3000 \
  RUST_LOG='laravel::mail=debug' LOG_STDERR_LEVEL=debug cargo run --locked
```

アカウント画面の「確認メールを送信」、またはログイン画面の「パスワードを忘れた方」を選ぶと、開発用メール本文がターミナルに出ます。確認リンクは対象アカウントで開きます。再設定リンクは1回限りで有効期間は60分です。既定のメモリキャッシュを使う場合はサーバー再起動で再設定トークンが失効します。開発ログには有効なリンクが含まれます。

実際の配信には、たとえば `MAIL_MAILER=resend`、`RESEND_API_KEY`、`MAIL_FROM_ADDRESS`、外部からアクセスできる `APP_URL` を設定します。メール確認は任意です。

### 外部ログインを試す

プロバイダーにコールバック URL `{APP_URL}/auth/{provider}/callback` を登録します。`provider` は `google`、`github`、`microsoft` のいずれかです。対応する `GOOGLE_CLIENT_ID` と `GOOGLE_CLIENT_SECRET` などの組を設定するとログインボタンが表示されます。必要に応じて `GOOGLE_REDIRECT_URI`、`GITHUB_REDIRECT_URI`、`MICROSOFT_REDIRECT_URI` でコールバック URL を指定できます。

初回はプロバイダーが確認済みとしたメールアドレスを使ってメンバーを作成し、以降はプロバイダー名と外部ユーザー ID でログインします。同じメールアドレスが登録済みなら元の方法でログインしてください。アプリが保存する外部認証情報はアカウントの対応関係のみです。

## 設定

| 環境変数 | 既定値 | 用途 |
| --- | --- | --- |
| `LAB_ADDR` | `127.0.0.1:3000` | サーバーの待受アドレス |
| `LAB_DB` | `data/lab.sqlite3` | SQLite ファイルのパス |
| `LAB_HOST` | 未設定 | localhost とループバック IP に加えて許可するホスト名（ポートを除く） |

暗号化キーは初回起動時に生成して SQLite に保存し、`APP_KEY` の指定も利用できます。ログインセッションは DB と同じ場所の `*.sessions/` に保存します。HTTPS で運用する場合は `APP_URL` を実際の HTTPS URL に設定します。

画面のソースは `public/`、ルーティングは `src/main.rs`、予約処理は `src/store.rs`、テーブル定義・初期装置データは `database/` にあります。DB アクセスは Laravel の ORM・Query Builder と、Laravel が管理する接続プール上の SQLx に統一しています。予約変更は単一の `BEGIN IMMEDIATE` トランザクションで処理し、時間の重複は DB トリガーでも検査します。

## 動作確認

```sh
cargo build --locked
python3 tests/reservations.py
```

HTTP 統合テストは一時 DB と専用ポートを使います。予約競合、再起動後の永続化、セッション・CSRF、本人・管理者の権限、旧予約移行、メール確認、再設定リンクと GitHub ログインを検証します。さらに優先枠の競合・期限切れ、再起動後の承認、装置別の権限、月境界の集計と CSV の一致を検証します。メールは一時ログ、外部ログインはローカルの模擬プロバイダーを使います。

画面の回帰テストは、Python Playwright と Chromium を利用できる環境で `python3 tests/booking_ui.py -v` を実行します。Chromium の実行ファイルは `CHROMIUM_BIN` でも指定できます。

顕微鏡の写真は [Unsplash](https://images.unsplash.com/photo-1518152006812-edab29b069ac) の画像を同梱しています。

画面書体は IBM Plex Sans JP です。通常の画面用に Google Fonts が配布する文字サブセットを同梱し、追加の日本語文字には IBM 配布の完全版 WOFF2 を利用します。フォントはアプリから配信します。[Google Fonts](https://fonts.google.com/specimen/IBM+Plex+Sans+JP) · [IBM 配布元](https://github.com/IBM/plex/tree/ba3013d72a8419a22c758cc51c44e04ac7ea565b/packages/plex-sans-jp) · [SIL Open Font License](public/fonts/license.txt)
