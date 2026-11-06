# 展開した束のファイルに展開した時刻を付ける (2026-10-29)

調査 [bundle-zero-mtime-stale-cache-2026-10-29.md](../research/done/bundle-zero-mtime-stale-cache-2026-10-29.md)。
WebVensim を v0.3.1 にした直後、dev でエディタが起動しなくなった件 ([webvensim-phone-ui-2026-10-29.md](webvensim-phone-ui-2026-10-29.md) の続き)。

## 変えたこと

- `scripts/assets-dist.py` の `unpack_bundle`
  - 展開のフィルタで、各ファイルの時刻を展開した時刻にした。
  - 安全のフィルタ (`data_filter`: 束の外に書かない・デバイス無し・set-uid 無し) はそのまま通す。
  - 展開は束の sha256 が変わったときだけ走る。時刻が変わるのは、中身が変わったときだけになる。
- `scripts/tests/test_assets_dist.py`: 時刻 0 のアーカイブを展開すると、ファイルとフォルダが展開した時刻を持つ。直す前のコードでは落ちる。
- `docs/native-stack-distribution.md` に、展開したファイルの時刻のことを書いた。

## 確かめたこと

- `test_assets_dist.py` 12 件。
- dev
  - `public/libs/webvensim` を展開し直した (印を消して `ensure`)。
  - `embed.html` の ETag は `W/"396-1793242257383"` になり、古い `W/"396-0"` での問い合わせには 200 が返る。
  - 新しい `embed.html` が指す `assets/embed-DjQ8-mpi.js` は `text/javascript` で返る。
  - ブラウザは読み込み直すだけで新しいエディタを受け取る。キャッシュを消す必要は無い。

## ほかの機械

すでに WebVensim の束を時刻 0 で展開した機械では、印 (`.bundle-sha256`) が合うので、次のセットアップでも展開し直さない。
そこでは、古い `embed.html` を手元に持つブラウザは直らない。直すには、次のどちらか。

- `apps/frontend-web/public/libs/webvensim/.bundle-sha256` を消して `scripts/assets-dist.py ensure web-assets.manifest.json` を流す (dev ではこうした)。
- 次に WebVensim の版を上げる。その展開で時刻が付く。
