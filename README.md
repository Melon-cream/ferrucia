# Ferrucia

## これは何

Ferrucia（フェルシア）は、Laravel for Rust を利用して作られた Web IRC クライアント。
サーバー側の 1 プロセスが IRC ネットワークへ常時参加し、ブラウザからは WebSocket で接続する。

## 特徴

- プレーンな HTML/JavaScript を利用した UI
- 自分の nick とハイライトワードへの言及を集めた Mentions 画面
- IRC network の全メッセージを流し見する Feed 画面
- IRC network の全メッセージを常時表示するペイン
- 複数行貼り付け時の確認画面
- 通知機能
- 日付ごとのテキストログ
- 他クライアントからログをインポート
- 軽量な全文検索
- UTF-8 と ISO-2022-JP に対応
- 送信キューで連投を抑える Flood 制御
- レスポンシブ対応
- Rust で書くプラグイン機能

## インストール

Docker と k8sを前提とする。

### Docker を利用する場合

```sh
git clone https://github.com/melon-cream/ferrucia.git ferrucia && cd ferrucia
docker compose -f docker/compose.yaml run --rm app ferrucia token:generate          # ログイン用のトークン
docker compose -f docker/compose.yaml up -d
```

ログイン用のトークンはこのとき 1 回だけ表示され、サーバーにはハッシュだけが残る。トークンの扱いと
ほかの設定は [docs/configuration.md](docs/configuration.md) にある。

開発環境での起動は [CONTRIBUTING.md](CONTRIBUTING.md) を参照。

## 使い方

1. ブラウザで `http://localhost:3000` を開き、`token:generate` で表示されたトークンを入力する
2. サイドバーの Networks の `+` でネットワークを追加し、接続する
3. Channels の `+` でチャンネルに入る

| 操作 | キー |
| --- | --- |
| 送信（PRIVMSG） | Enter |
| NOTICE で送信 | Ctrl+Enter / Cmd+Enter |
| 改行（複数行の確認画面を開く） | Shift+Enter |
| スニペットのパレット | Ctrl+K |
| 検索 | Ctrl+Shift+L |
| 開いているポップアップを閉じる | Esc |

通知を受け取りたい場合は、Settings の Notifications を Enable にする。

## ログのインポート

次の形式のテキストログを取り込める。取り込み先の network を先に Ferrucia で参加しておく。

```
[<ISO 8601 UTC>] <nick> 本文
[<YYYY-MM-DD HH:mm:ss>] <nick> 本文
```

- 時刻は ISO 8601（ミリ秒付き）と旧形式の `YYYY-MM-DD HH:mm:ss`（UTC として解釈）の両方
- 取り込まれる行
  - `<nick> 本文` — 通常の発言
  - `-nick- 本文` — NOTICE
  - `* nick 本文` — 行動（ACTION）
  - `[<時刻>] | 続き` — 複数行の発言の続き行として、直前の発言に連結する
- 取り込まれない行
  - `*** ...` のイベント行（入退室、ニックネーム変更、キック、モード、トピックなど）
  - 時刻の形が合わない行、本文の形が合わない行 — 行番号つきで標準エラーに出る
  - 対応する発言が無い複数行
  - 空行
- 同じファイルを再実行しても重複しない

### 1 ファイルずつ取り込む

1 ファイルずつ取り込む場合は、チャンネルを名指しする。チャンネルが無ければ参加状態で作る。

```sh
docker compose -f docker/compose.yaml run --rm -v /path/to/logs:/import:ro app ferrucia log:import /import/<file>.log --network <name> --channel '#channel'
```

### ディレクトリごと取り込む

ログの入ったディレクトリごと取り込む場合は、再帰的に `*.log` を集め、既知の配置に
合うものだけを取り込む。チャンネルが無ければ参加状態で作る。

```sh
docker compose -f docker/compose.yaml run --rm -v /path/to/logs:/import:ro app ferrucia log:import /import --network <name>
```

対応する配置は次の 2 つである。network は上の配置から推測せず、`--network` で渡す。

- `<channel>.log` — ファイル名のステムがチャンネル名になる
- `<network>/<channel>/<YYYY>/<YYYY-MM>.log` — `<channel>` ディレクトリ名がチャンネル名になる。
  この形で取り込むときは、channel
  ディレクトリの 1 つ上（network のディレクトリ、またはその上）を渡すこと。
  channel ディレクトリそのものを渡すと、配置に合わないとしてエラーが返る。

## ドキュメント

- [docs/configuration.md](docs/configuration.md): 環境変数、通知、ログの形式
- [docs/DESIGN.md](docs/DESIGN.md): 画面を変えるときの規約（開発者向け）
- [CONTRIBUTING.md](CONTRIBUTING.md): ビルド、テスト、プラグインの書き方

## ライセンス

MIT（[LICENSE.md](LICENSE.md)）
