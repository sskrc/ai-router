# RAG System

自分のサーバーで動かすファイルサーバーです。
ふつうのファイルサーバーでは、置いたファイルを名前でしか探せません。
このシステムは、置かれたファイルの中身 (文書の本文、画像に写った文字、音声や動画の発話、写真に写っているもの) を読み取ってインデックスし、中身で検索したり、AI チャットで内容を尋ねたりできるようにします。
読み取りに使うモデル (OCR・文字起こし・埋め込み・LLM) は、既定ではすべて同じマシンの上で動きます。

ファイルそのものは Web UI・WebDAV・SMB から読み書きでき、100 種類を超える形式をブラウザの中で開けます。

## 主な機能

- ファイルサーバー — FUSE の仮想ファイルシステム。Web UI・WebDAV・SMB (任意) から読み書きでき、複数のディスクをストレージプールにまとめてミラーできる
- 多形式プレビュー — 画像 (RAW/PSD 含む)・動画・音声・Office/PDF・3D/CAD・DICOM・ROM (エミュレータ実行)・楽譜・UTAU/Vocaloid 歌声合成など、100 種類以上の形式をブラウザ内で表示 → [docs/frontend-preview.md](docs/frontend-preview.md)
- RAG 検索と AI チャット — 保存したファイルの中身を抽出・チャンク化・ベクトル化 (BGE-M3) して Qdrant に登録。AI チャットはツールを呼びながら検索・ファイル操作・Web 検索を進める → [docs/ai-features.md](docs/ai-features.md) / [docs/AI_Chat.md](docs/AI_Chat.md)
- 写真管理 (Photo Explorer) — 顔検出と人物ごとのまとめ (InsightFace)、言葉で写真を探す検索 (画像埋め込み・キャプション・OCR の融合)、類似・重複写真のグループ、タイムライン、カメラ・撮影地・撮影日での絞り込み
- AI 処理 — OCR (Yomitoku・日本語対応)、音声・動画の文字起こし (whisper.cpp)、画像キャプション、Real-ESRGAN による画像の高解像度化
- 共有・公開 — パスワード・期限付きの共有リンク、書き込みできる共有、共有フォトギャラリー、HTML の Web 公開 → [docs/sharing.md](docs/sharing.md)
- 共同編集 — テキストは Yjs (CRDT) によるリアルタイム共同編集、Office 文書は Collabora Online (WOPI) で編集
- 認証 — Authentik (OIDC + LDAP) によるシングルサインオン。SSSD を通して POSIX ユーザーに対応付ける

## アーキテクチャ概要

```mermaid
graph TB
    subgraph クライアント
        Browser[ブラウザ<br/>React 19 + Vite]
    end

    Caddy[Caddy<br/>リバースプロキシ]

    subgraph アプリケーション
        Backend[backend-rs Rust<br/>FUSE + Axum API + ワーカー群]
        AIWorker[ai-worker Python<br/>OCR / 顔認識 / CLIP]
        IndexWorker[rag_index_worker<br/>RAG インデックス]
    end

    subgraph ネイティブ推論
        Llama[llama.cpp<br/>BGE-M3 埋め込み]
        Whisper[whisper.cpp<br/>文字起こし]
        Ollama[Ollama<br/>チャット / ビジョン]
    end

    subgraph サポートサービス Docker
        TaskDB[(SQLite<br/>耐久タスクキュー)]
        Qdrant[(Qdrant<br/>ベクトルDB)]
        Collabora[Collabora Online<br/>Office 編集]
        Authentik[Authentik<br/>認証 OIDC/LDAP]
        SearXNG[SearXNG<br/>Web 検索]
    end

    Browser --> Caddy --> Backend
    Backend --> AIWorker
    Backend --> TaskDB
    IndexWorker -->|HTTP claim/ack| Backend
    IndexWorker --> Qdrant
    IndexWorker --> Llama
    IndexWorker --> Whisper
    Backend --> Ollama
    Backend --> Collabora
    Backend --> Authentik
    Backend --> SearXNG
```

詳細は [docs/architecture.md](docs/architecture.md) を参照してください。

## リポジトリ構成

```
apps/
  backend-rs/       Rust バックエンド (FUSE 仮想FS + Axum API + 各種ワーカー)
  frontend-web/     React 19 + TypeScript + Vite の Web UI
  ai-router-admin/  AI-Router の管理画面 (Vite + React。pnpm の workspace で frontend-web と lockfile を共有)
  ui-kit/           共通の部品・テーマ・Markdown・訳のパッケージ (@rag-system/ui-kit。pnpm の workspace)
  chat-ui/          チャットの画面のパッケージ (@rag-system/chat-ui。ui-kit と ai-types の上に載り、アプリは ChatHost と ChatTransport を渡す)
  ai-types/         AI の取り決めの型のパッケージ (@rag-system/ai-types。Rust の試験が書き出す。手で書かない)
  ai-worker/        Python (FastAPI) AI ワーカー — OCR・顔認識・CLIP 埋め込み
native-stack/       llama.cpp / whisper.cpp のソースとプレビルドバイナリ
deploy/             サポートサービス設定 (SearXNG など)
benchmarks/         起動時ベンチマーク用のサンプルメディア
scripts/            native-stack・web-assets の配布、設定表の検査などの補助スクリプト
viewer/             KiCad ビューアの参考実装 (フロントエンドの KiCad パーサの移植元)
logo/               ロゴとモバイルアプリのアイコンの原画
docs/               ドキュメント
async-setup.sh      一括セットアップスクリプト (LXD コンテナに全スタックを構築)。中身は setup/ に分けてある
setup/              セットアップの中身 (共通の部品・ホストの手順・コンテナのインストーラ・dev の手順)
git-update.sh       指定したパスの変更を確かめてからコミットし origin/main へ push する補助スクリプト
```

## セットアップ

Ubuntu ホスト上で、LXD コンテナ内にスタック全体を自動構築します。

```bash
# 開発モード (設定ファイルは rag-dev.toml)
./async-setup.sh --dev

# 本番モード (設定ファイルは rag-deploy.toml)
./async-setup.sh

# 全設定の一覧と説明
./async-setup.sh settings

# 設定だけを当て直す (入れ直さない)
./async-setup.sh apply-config
```

GPU (NVIDIA / AMD / Intel) は自動検出してパススルーされます。
セットアップの詳細・設定項目は [docs/setup.md](docs/setup.md) を参照してください。

## ドキュメント

| ドキュメント | 内容 |
| --- | --- |
| [docs/architecture.md](docs/architecture.md) | システム全体のアーキテクチャ・コンポーネント構成 |
| [docs/setup.md](docs/setup.md) | セットアップスクリプトの動作と設定項目 |
| [docs/backends.md](docs/backends.md) | ストレージバックエンド (ObjectStorage / FileSystem / GoogleDrive) |
| [docs/frontend-preview.md](docs/frontend-preview.md) | フロントエンドでプレビューできるファイル形式と機能 |
| [docs/ai-features.md](docs/ai-features.md) | RAG インデックス・OCR・文字起こし・写真 AI などの AI 機能 |
| [docs/AI_Chat.md](docs/AI_Chat.md) | AI チャットのツールリファレンス |
| [docs/sharing.md](docs/sharing.md) | 共有リンク・Web 公開・WebDAV・SMB・共同編集 |
| [docs/native-stack-distribution.md](docs/native-stack-distribution.md) | git に載せない大きなバイナリ・モデル・フロントエンドのランタイムの配布 |
| [docs/AI/](docs/AI/) | AI エージェントとの作業記録 (調査結果・修正方針・修正内容) |

## 技術スタック

| レイヤー | 技術 |
| --- | --- |
| フロントエンド | React 19, TypeScript, Vite, Monaco Editor, Three.js, i18next (日英) |
| バックエンド | Rust (Axum, fuser, yrs, rusqlite), SQLite |
| AI ワーカー | Python (FastAPI), Yomitoku, InsightFace, 画像埋め込み (transformers。既定は SigLIP 2), ONNX Runtime |
| 推論 | llama.cpp (BGE-M3), whisper.cpp (large-v3-turbo), Ollama, Real-ESRGAN |
| インフラ | LXD, Docker (Qdrant, Collabora, Authentik, SearXNG), Caddy, systemd |
