# 設定

## 環境変数

| 変数 | 既定値 | 用途 |
| --- | --- | --- |
| `APP_KEY` | 未設定なら自動生成 | 暗号化鍵。未設定のときは、データベースと同じディレクトリの `app.key`に作って使い回す。固定したいときだけ `.env` に置く |
| `APP_URL` | `http://localhost:8000` | アプリケーションの URL |
| `DATABASE_URL` | `sqlite://storage/app/database.sqlite?mode=rwc` | SQLite データベースの URL（Docker と k8s では `sqlite:///data/ferrucia-client.db?mode=rwc`） |
| `LOG_DIR` | `storage/app/logs` | テキストログの置き場所（基準ディレクトリからの相対、または絶対パス） |
| `LOG_TIMEZONE` | `Asia/Tokyo` | ログの時刻と日付の切り替えに使うタイムゾーン |
| `LOG_PATH_TEMPLATE` | `{network}/{channel}/{year}/{year}-{month}.log` | ログのファイル名。`{network}` `{channel}` `{date}` `{year}` `{month}` `{day}` が使える。相対パスのみで `..` は不可 |
| `LOG_EXCLUDE_NICKS` | なし | ログに書かない nick（カンマ区切り、大文字小文字は区別しない）。bot の発言を除くのに使う |
| `IRC_FLOOD_BURST` | `4` | 待たずに送れる件数 |
| `IRC_FLOOD_DELAY_MS` | `1000` | それ以降の送信間隔（ミリ秒） |
| `IRC_FLOOD_LIMIT` | `100` | network ごとに溜められる送信待ちの上限 |
| `VAPID_PUBLIC_KEY` | 未設定なら自動生成 | 通知用の公開鍵（base64url）。`VAPID_PRIVATE_KEY` と一緒に未設定のときは、データベースと同じディレクトリの `vapid.key` に鍵ペアを作って使い回す。片方だけを置くと設定ミスとして扱う |
| `VAPID_PRIVATE_KEY` | 未設定なら自動生成 | 通知用の秘密鍵（base64url）。`vapid.key` に公開鍵と一緒に 1 行ずつ置く。同上 |
| `VAPID_SUBJECT` | `mailto:admin@localhost` | 通知サービスに伝える連絡先 |
| `TRUST_PROXY` | `false` | `true` でリバースプロキシの `X-Forwarded-*` を信頼する |
| `TRUSTED_HOSTS` | なし | 受け付けるホスト名（カンマ区切り、`*` はすべて）。未設定なら `APP_URL` のホストだけ |
| `APP_PORT` | `3000` | Docker がホスト側に公開するポート |

## トークン

API と WebSocket の認証に使うトークンは、データベースに SHA-256 のハッシュだけを保存する。
平文は実行したターミナルに 1 回だけ表示される。

```sh
docker compose -f docker/compose.yaml run --rm app ferrucia token:generate   # 未設定のときだけ作る
docker compose -f docker/compose.yaml run --rm app ferrucia token:rotate     # 作り直す。古いトークンはすぐ使えなくなる
```

忘れたときは `token:rotate` で
作り直す。データベースのテーブルを使うので、初回はマイグレーションの後に実行する。

## 通知

データベースと同じボリュームの `vapid.key` と`app.key` はバックアップの対象にすること（失うと既存の
ブラウザ登録が使えなくなる）。

既存環境で手元に鍵ペアがある場合は、次のコマンドで出して環境変数に入れることもできる。

```sh
docker compose -f docker/compose.yaml run --rm app ferrucia push:generate-vapid
```

ブラウザでは Settings の Notifications に状態が出る。Enable でそのブラウザを登録し、Send test で
試しに送れる。通知対象は自分の nick を含む発言、ハイライトワードに一致する発言、
プライベートメッセージ。

## ログの形式

PRIVMSG と NOTICE の本文だけを、受信と送信の両方について 1 行ずつ書く。入退室などの出来事は
画面には出すが、テキストログには書かない。

```
[2026-12-19 14:32:01] <nickname> message body
```

既定の保存先は `LOG_DIR` の下で、`{network}/{channel}/{year}/{year}-{month}.log` の形になる。
年と月は `LOG_TIMEZONE` で見た日付から取る。

```
<LOG_DIR>/<network>/_<channel>/<YYYY>/<YYYY-MM>.log
例: /data/logs/localtest/_test/2026/2026-12.log
```

- チャンネル名は先頭の `#` を `_` に置き換えて使う
- ファイルは月ごとに分かれる。日ごとに分けたい場合は `LOG_PATH_TEMPLATE` を
  `{network}/{channel}/{date}.log` のように変える（使える置換は
  `{network}`、`{channel}`、`{date}`、`{year}`、`{month}`、`{day}`。絶対パスと `..` は使えない）
- テンプレートを途中で変更した場合、既存のログは移行されない。既に書かれた行は、DBに残るパスからそのまま読まれる

