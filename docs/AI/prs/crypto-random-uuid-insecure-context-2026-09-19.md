# 平文 HTTP で `crypto.randomUUID is not a function` になるのを直す (2026-09-19)

ファイルをドロップした瞬間に `FileUploadProvider.tsx:156` で `TypeError: crypto.randomUUID is not a function`
が投げられ、アップロードが始まらなかった。

## 何が起きていたか

`crypto.randomUUID()` は **secure context 限定の Web API** で、`https:`、`localhost`、`127.0.0.1`、`file:`
でしか露出しない。dev インスタンスは `http://100.89.33.65:28080` (Tailscale の IP を平文 HTTP で)
なので `globalThis.crypto` は存在するが `randomUUID` プロパティだけが無く、呼ぶと TypeError になる。
一方 `crypto.getRandomValues()` は insecure context でも使える。

同じ罠を踏んでいたのは `FileUploadProvider` の 3 か所だけで、`collabSession.ts` と `chatAttachments.ts`
は別々に自前のフォールバックを持っていた (前者は `client-<time>-<rand>`、後者は 32 桁 hex)。
UUID の作り方が 3 通りあって、そのうち 1 通りだけが壊れていた。

## 変えたもの

| ファイル | 内容 |
| --- | --- |
| `utils/randomId.ts` (新規) | `randomUUID()` を 1 本化。`crypto.randomUUID` → `getRandomValues` で v4 を手組み → `Math.random` の 3 段。version / variant ニブルを立てるので出力は常に RFC 4122 v4 の形 |
| `contexts/FileUploadProvider.tsx` | `crypto.randomUUID()` 3 か所 (mkdir ジョブ・アップロードジョブ・削除ジョブ) を `randomUUID()` に |
| `Viewers/Code/collabSession.ts` | ローカルの `createClientId` を削除し `randomUUID()` に。client id の形が `client-…` から UUID に変わるが、サーバーは不透明な文字列として扱っているだけ |
| `AIChat/chatAttachments.ts` | `safeRandomId` を削除し `randomUUID()` に。`attachmentIdForFile` と `restoreAttachmentForEditing` の 2 か所 |
| `AIChat/chatHistoryPersistence.ts` | `safeRandomId` の唯一の外部 import を `randomUUID` に |
| `AIChat/__tests__/chatAttachments.test.ts` | `safeRandomId` の衝突テストを削除 (ヘルパー側の suite に移動) |
| `utils/__tests__/randomId.test.ts` (新規) | 5 件: ネイティブ委譲 / `randomUUID` 無し + `getRandomValues` 有り (= 平文 HTTP の形) / Web Crypto 皆無 / version・variant バイト以外を触らない / 5,000 件で衝突しない |

## 判断の理由

**なぜ Caddy に TLS を足して secure context にする、で済ませないのか。** それは運用の話で、
コードが「HTTPS でしか動かない」前提を持つ理由にはならない。LAN 直アクセスや Tailscale 経由の
平文運用は今後も残る。API の可用性の差はヘルパーで吸収するのが正しい層。

**なぜ `uuid` npm パッケージを使わないのか。** `package.json` に `uuid@8` はあるが、使っているのは
ベンダリング済みの `lib/utaformatix-core/utaformatix-core.mjs` だけで、アプリ本体は import
していない。20 行で書ける処理に依存を増やす理由がない。効率化 (段 7) で「import 0 件の依存を外す」
方向に進めている最中でもある。

**なぜ形を v4 UUID に揃えるのか。** 旧 `safeRandomId` は環境によって UUID / 32 桁 hex / `<time>-<rand>`
の 3 形式を返していた。ID は不透明なので動作上は問題ないが、ログや DB に残ったときに
「どの環境で作られたか」で形が違うのは読む側の負担になる。1 形式に寄せる。

**なぜ `Math.random` の段を残すのか。** `globalThis.crypto` 自体が無い環境 (古い WebView、
一部の埋め込みブラウザ) が理論上ある。これらの ID は 1 ページセッション内での一意性しか要らず
秘密ではないので、暗号学的強度が落ちても実害はない。落ちるより動く方がよい。

## 検証

- `tsc -p tsconfig.app.json --noEmit` 通過
- `eslint` 変更 7 ファイル: error 0 (warning は既存の `any` のみ)
- `vitest run` (コンテナ): 35 ファイル / 460 テスト全通過。新規 5 件を含む
- 実ブラウザ: 下記「実測」を参照

### 実測

ホストの headless Chrome (`google-chrome --headless=new`、ランダム `--remote-debugging-port` +
使い捨てプロファイル) を Node 22 組み込み WebSocket で CDP 接続し、実際の dev 画面
`http://100.89.33.65:28080/` を開いて `Runtime.evaluate` した値。

| 式 | 値 |
| --- | --- |
| `window.isSecureContext` | `false` |
| `typeof crypto` | `object` |
| `typeof crypto.randomUUID` | **`undefined`** |
| `typeof crypto.getRandomValues` | `function` |
| `crypto.randomUUID()` | `TypeError: crypto.randomUUID is not a function` (報告と同一) |
| `import('/src/utils/randomId.ts').then(m => m.randomUUID())` | `c205e4a6-c806-4540-8963-e58d3cab21a5` |
| 3 回呼んで全部 v4 の正規表現に合うか | `true` |

「`crypto` はあるのに `randomUUID` だけ無い」= secure context 制限そのもの。スクリプトは
scratchpad の `cdp-randomuuid-check.mjs` (使い捨て)。

## 補足: フロントで ID を作っている場所

今回の修正で、フロントエンドが自分で識別子を生成するのは `utils/randomId.ts` を通る 4 経路に
なった。

| 経路 | 用途 | 寿命 |
| --- | --- | --- |
| `FileUploadProvider` | 転送パネルの job id (アップロード / mkdir / 削除) | ページセッション内 |
| `collabSession` | 共同編集 WebSocket の `client_id` | 接続中 |
| `chatAttachments` | チャット添付の id | 会話中 (localStorage に永続化されることもある) |
| `chatHistoryPersistence` | 復元時に id を欠いた添付の穴埋め | 同上 |

これ以外 (`GrowiMarkdownPreview` の mermaid コンテナ id) は `Math.random` の短い文字列で、
UUID ではなく DOM id なので対象外。ファイル UUID や共有リンクなど**永続する UUID は全部
バックエンド (Rust の `Uuid::new_v4`) が発行**していて、フロントは受け取るだけ。
