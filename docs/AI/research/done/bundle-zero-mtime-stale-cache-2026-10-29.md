# 束を更新すると WebVensim のエディタが起動しない (2026-10-29)

直した内容は [bundle-zero-mtime-stale-cache-2026-10-29.md (prs)](../../prs/bundle-zero-mtime-stale-cache-2026-10-29.md)。

## 起きたこと

WebVensim の束を v0.3.1 にしたあと、dev で `.mdl` を開くと「WebVensim のエディタが起動しませんでした」になった。
エディタが 20 秒たっても `wv:ready` を返さず、ビューアが諦めている。

## 原因

- WebVensim の束 (`webvensim-embed.tar.gz`) は、同じソースから同じバイト列になるよう、全部のファイルの時刻を 0 にそろえている。
- `assets-dist.py` の展開 (`tar.extractall`) はアーカイブの時刻を保つ。展開した `embed.html` の時刻は 1970-01-01 になる。
- v0.2.1・v0.3.0・v0.3.1 の `embed.html` は、どれも 396 バイト。中身の違いは、指す `assets/embed-<hash>.js` の名前だけ。
- dev の配り手 (Vite) は ETag を「大きさ-時刻」で作る。3 つの版の ETag はどれも `W/"396-0"` になる。
  Caddy の `file_server` も、時刻と大きさから ETag を作る。
- `embed.html` は `Cache-Control: no-cache` なので、ブラウザは毎回問い合わせる。ETag が同じなので 304 が返り、手元の古い `embed.html` を使い続ける。
- 古い `embed.html` は、もう無い `assets/embed-XQVXXHHE.js` を読む。SPA の代わりの `index.html` が `text/html` で返り、モジュールとして動かない。エディタは起動しない。

dev で確かめたこと:

- `If-None-Match: W/"396-0"` を付けた問い合わせに 304。
- 古い `assets/embed-XQVXXHHE.js` は 200 で `text/html`。

## ほかの束

時刻が 0 なのは `webvensim-embed` だけだった。native の 15 の束と、web の emulatorjs・ruffle・scratch-gui は、ビルドのときの時刻を持つ。
`.pyc` を含む束は無い (展開の時刻を変えても、Python のキャッシュの照合は崩れない)。
