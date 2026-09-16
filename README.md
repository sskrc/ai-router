# RAG System

セルフホスト型のインテリジェント・ファイルサーバーです。
通常のファイルサーバーとして使えることに加えて、保存したファイルを AI が自動でインデックスし、RAG 検索・AI チャット・写真管理・100 種類を超えるファイル形式のブラウザプレビューを提供します。

## 主な機能

- **ファイルサーバー** — FUSE ベースの仮想ファイルシステム。Web UI・WebDAV からアクセスでき、ミラーリング・ストレージプール管理に対応
- **多形式プレビュー** — 画像 (RAW/PSD 含む)・動画・音声・Office/PDF・3D/CAD・DICOM・ROM (エミュレータ実行)・楽譜・UTAU/Vocaloid 歌声合成など、100 種類以上の形式をブラウザ内で表示 → [docs/frontend-preview.md](docs/frontend-preview.md)
- **RAG 検索 / AI チャット** — 保存ファイルを自動で抽出・チャンク化・ベクトル化 (BGE-M3) して Qdrant に登録。AI チャットからツールループで検索・ファイル操作・Web 検索が可能 → [docs/ai-features.md](docs/ai-features.md) / [docs/AI_Chat.md](docs/AI_Chat.md)
- **写真管理 (Photo Explorer)** — 顔検出・人物クラスタリング (InsightFace)、CLIP 埋め込みによる類似検索、タイムライン、カメラ・撮影地・撮影日での絞り込み
- **AI 処理** — OCR (Yomitoku・日本語対応)、音声/動画の文字起こし (whisper.cpp)、画像キャプション、Real-ESRGAN による画像アップスケール
- **共有・公開** — パスワード/期限付き共有リンク、書き込み可能な共有、共有フォトギャラリー、HTML の Web 公開 → [docs/sharing.md](docs/sharing.md)
- **共同編集** — テキストは Yjs (CRDT) によるリアルタイム共同編集、Office 文書は Collabora Online (WOPI) で編集
- **認証** — Authentik (OIDC + LDAP) によるシングルサインオン。SSSD 経由で POSIX ユーザーにマッピング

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
  ai-worker/        Python (FastAPI) AI ワーカー — OCR・顔認識・CLIP 埋め込み
native-stack/       llama.cpp / whisper.cpp のソースとプレビルドバイナリ
deploy/             サポートサービス設定 (SearXNG など)
authentik-config/   Authentik 自動セットアップ用テンプレート
sssd-config/        SSSD 設定テンプレート (LDAP → POSIX ユーザー)
benchmarks/         起動時ベンチマーク用のサンプルメディア
test/               Python 実装 vs ネイティブ実装の比較ベンチマーク
docs/               ドキュメント
async-setup.sh      一括セットアップスクリプト (LXD コンテナに全スタックを構築)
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
| [docs/sharing.md](docs/sharing.md) | 共有リンク・Web 公開・WebDAV・共同編集 |
| [docs/AI/](docs/AI/) | AI エージェントとの作業記録 (調査結果・修正方針・修正内容) |

## 技術スタック

| レイヤー | 技術 |
| --- | --- |
| フロントエンド | React 19, TypeScript, Vite, Monaco Editor, Three.js, i18next (日英) |
| バックエンド | Rust (Axum, fuser, yrs, rusqlite), SQLite |
| AI ワーカー | Python (FastAPI), Yomitoku, InsightFace, CLIP (transformers), ONNX Runtime |
| 推論 | llama.cpp (BGE-M3), whisper.cpp (large-v3-turbo), Ollama, Real-ESRGAN |
| インフラ | LXD, Docker (Qdrant, Collabora, Authentik, SearXNG), Caddy, systemd |
