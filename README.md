# LabDeck — 研究室装置予約

研究室の共用装置を日別タイムラインから予約する日本語の Web アプリです。HTTP ルーティングとサーバーには `laravel-rust 0.1.1`、永続化には `rusqlite` と同梱の SQLite を使っています。

![予約ダッシュボード](docs/dashboard.webp)

## 起動

Rust 1.99 以降と C コンパイラが必要です。リポジトリのルートで実行します。

```sh
cargo run --locked
```

ブラウザで <http://localhost:3000> を開き、「はじめての方は利用者登録」からメンバーを作成してください。初回起動時に `data/lab.sqlite3` を作成し、装置6台と当日から3日分のサンプル予約を登録します。データは次回起動時にも引き継がれます。フロントエンドはバイナリに同梱され、Docker、Node.js、外部 DB のセットアップは不要です。

## 使い方

- **ダッシュボード**で装置数、待機中の台数、当日の予約数と点検台数を確認できます。待機・使用中は予約時刻から算出します。
- **予約スケジュール**で日付を送り、空き枠をクリックして予約します。利用時間は日本時間の 08:00〜20:00、30分単位です。隣接する予約を登録できます。点検中の装置、重複する時間帯、過去の開始時刻は予約できません。
- **装置カタログ**で装置名・管理番号・設置室を検索し、カテゴリで絞り込めます。装置詳細から予約に進めます。
- **自分の予約**で、開始前の予約の日時・装置・利用目的を変更したり、取り消したりできます。変更先が既に埋まっている場合、元の予約が維持されます。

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

画面のソースは `public/`、ルーティングは `src/main.rs`、予約処理は `src/store.rs`、テーブル定義・初期装置データは `database/` にあります。予約変更は単一の SQLite トランザクションで処理し、時間の重複は DB トリガーでも検査します。

## 動作確認

```sh
cargo build --locked
python3 tests/reservations.py
```

HTTP 統合テストは一時 DB と専用ポートを使います。予約競合、再起動後の永続化、セッション・CSRF、本人・管理者の権限、旧予約移行、メール確認、再設定リンクと GitHub ログインを検証します。メールは一時ログ、外部ログインはローカルの模擬プロバイダーを使います。

顕微鏡の写真は [Unsplash](https://images.unsplash.com/photo-1518152006812-edab29b069ac) の画像を同梱しています。
