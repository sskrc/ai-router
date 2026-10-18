# 入れたサービスからエンドポイントの表を作り、run_code の像と使うを分けた (段 C6、2026-10-17)

方針: [architecture-review-2026-10-16.md](../plan/done/architecture-review-2026-10-16.md) の段 C6 (AR-40)。前の段: `architecture-review-typed-settings-2026-10-17.md`。

「入れる」スイッチ (`INSTALL_AI_YOMITOKU`・`FACE`・`CLIP`・`WHISPER`・`INSTALL_OLLAMA`) と「使う」スイッチ (`FS_YOMITOKU_OCR_ENABLED`・`PHOTO_FACE_DETECTION_ENABLED` など) が別々で、互いを導かなかった。入れていないサービスも、既定のエンドポイントの表は 127.0.0.1:860x を指したままで、使うスイッチも既定で on だった。`INSTALL_AI_FACE=false` の構成でも、顔検出の仕事は存在しないサービスへ向かった。写真のワーカーは、表に行が無いと既定の URL を作って送っていた。

`FS_CODE_SANDBOX_ENABLED` は管理画面で切り替えられるのに、像を作るのはセットアップの時点でそのスイッチが true のときだけだった。画面で on にしても、セットアップを流し直すまで動かなかった。

## 変えたこと

- AI のサービスを使えるかは、エンドポイントの表に行があるかで決める。
  - セットアップは、`AI_ENDPOINTS` を書かなければ、入れたサービスだけの表を作る (`installed_ai_endpoints_json`)。全部を入れたときはバックエンドの既定の表と同じで、それを試験が見る。何も入れなければ空の表になる。
  - 空の表は「AI のサービスが無い」構成として設定の検査を通る (前は 1 行以上が要った)。
  - `Settings::in_effect()`: 表に行の無いサービスのスイッチ (OCR・文字起こし・顔・CLIP) を off にした設定。仕事を配る所が使う: 写真のインデックスのスイッチ、RAG のインデックスのワーカー (取ってきた設定に当てる)、写真の意味の検索、ベンチマーク。設定の画面は、保存したとおりのスイッチを見せる。
  - 写真のワーカーとベンチマーク、`/ai/status` の OCR の調べは、表に行が無いときに既定の URL を作るのをやめた。行の無いサービスの段に残ったタスクは、再試行しない失敗で終わる。
- run_code の像は `INSTALL_CODE_SANDBOX` (既定 false) でセットアップが作る。使うかどうかは `FS_CODE_SANDBOX_ENABLED` (設定画面)。
  - `GET /api/fs/config/code-sandbox` (管理者) は、docker と像があるか (`ready`・`no_docker`・`no_image`) を返す。
  - 設定画面は、像が無ければスイッチを切り替えられなくし、理由と直し方を出す。すでに on のスイッチは、切るために触れる。
  - チャットの run_code が像を見つけられないときの文言も、`INSTALL_CODE_SANDBOX` を案内する。

## 確かめたこと

- 全体の試験 (Rust 1532 件、フロント 1812 件)・clippy・tsc・eslint・`scripts/check-settings-registry.sh`・`bash -n async-setup.sh` が通った。新しい試験: セットアップが入れたサービスから表を作ること (全部・一部・無し)、表に行の無いサービスが仕事を受けないこと。
- dev に入れて確かめた。
  - `GET /api/fs/config/code-sandbox` は `ready` (dev には像がある)。設定画面の run_code のスイッチは切り替えられ、保存すると「設定を更新しました」になる (CDP)。
  - dev の表には全部のサービスの行があるので、仕事の配り方は変わらない。
- 像が無いときの画面 (スイッチが無効になり、理由が出る) は、dev の像を消していないので、実画面では見ていない。
