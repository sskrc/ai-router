# dev (`ai-router-dev`) への配備: 束は呼び手には 1 つのモデル (2026-11-16)

対象は main の `3d8cf62` ([bundle-is-one-model-2026-11-16.md](bundle-is-one-model-2026-11-16.md))。コードは変えていない (配備と実機の確かめだけ)。手順は [dev-deploy-admin-redesign-2026-11-16.md](dev-deploy-admin-redesign-2026-11-16.md) と同じ (`git archive HEAD` を `~/ai-router-2026-11-09-clean` へ `rsync --delete`・1 コミット (`b7cfa91`)・`HEAVY_MEM=6G ~/claude-heavy.sh -- env CARGO_BUILD_JOBS=3 DEV_PUBLIC_BIND_ADDRESS=10.172.186.1 ./ai-router-setup.sh --dev`)。スキーマは変わっていない。**rc=0・1 分 55 秒**。コンテナは作り直さず、`ai-router` が新しい版で起動した。

## 確かめたこと (コンテナの中の `127.0.0.1:8700` から)

- `/ui/` が 200、`/admin/bundles` は束 3 本 (`Gemma4-12B`・`Gemma4-E4B`・`LFM3`) を、中の行の id つきで返す (管理側は今までどおり)。
- 一時トークン (方針 `models: ["*"]`・`services: ["llm"]`) で:
  - `GET /v1/models` は 7 件。束 3 本と、束に入っていない行 4 本。どの項目にも `kind` が無い。束の中の行は並ばない。
  - `GET /v1/capabilities` に `bundles` が無く、同じ 7 件が `rows[]` に並ぶ。
  - `GET /v1/models/<束の中の行の id>` は 404。
  - 一時トークンは確認後に取り消した (200)。
- 管理トークンの方針には LLM が入っていないので、`/v1/models` は空だった (確かめには一時トークンを使った)。

## 見られなかったこと

- ホスト側の `http://10.172.186.1:28190` は「not served on this port」を返した (コンテナの中は正常)。配備前からか今回からかは調べていない。
- チャットの実呼び出し (モデルを載せるため)。ai-chat は [ai-chat の Issue 1](https://github.com/sskrc/ai-chat/issues/1) の直しが済むまで、束の扱いが合わない。
