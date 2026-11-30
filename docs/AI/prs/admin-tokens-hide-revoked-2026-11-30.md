# 管理画面のトークンの表から取り消したトークンを外す (2026-11-30)

利用者の頼み: 取り消した (失効させた) トークンが生きているトークンと同じ表に並んでいて見づらいので、表に出さないでほしい。

前は [admin-tables-tokens-benchmark-2026-11-22.md](admin-tables-tokens-benchmark-2026-11-22.md) の B1 のとおり、取り消したトークンも表に残し、薄く「取り消し済み」と出していた。取り消したトークンは二度と使えず、表の上でできることも無い (編集・一時停止・取り消しのボタンは出していなかった) ので、表は「まだ効くトークン」だけの一覧にする。

## 変えたこと

| 何 | どこ |
| --- | --- |
| `GET /admin/tokens` の結果から `revoked_at` が入っているものを除いて表にする。取り消し済みの枝 (状態の「取り消し済み」・ボタンを隠す条件) を消した。行を薄くするのは一時的に無効なトークンだけなので、クラス名を `.revoked` から `.off` にした | `apps/ai-router-admin/src/screens/tokens/TokensScreen.tsx`・`TokensScreen.module.css` |
| 使わなくなった `admin.tokens.cell.revoked` を消した | `apps/ai-router-admin/src/locales/ja.json`・`en.json` |

## 変えなかったこと

- ルーターの API はそのまま。`GET /admin/tokens` と CLI の `token list` は取り消したトークンも返す (記録として残る)。
- 全部取り消し済みのときは、トークンが 1 つも無いときと同じ「トークンはありません。」を出す。

## 確かめたこと

`apps/ai-router-admin` で `pnpm typecheck`・`pnpm lint`・`pnpm test` (192 件) が通った。
