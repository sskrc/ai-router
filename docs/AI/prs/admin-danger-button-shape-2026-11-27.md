# 管理画面の赤いボタン (`ui-danger-solid`) に形を付けた (2026-11-27)

アンロードのダイアログの赤い「アンロード」のボタンが、隣の「キャンセル」と形がそろわず、詰まった赤い箱になっていた。

## 原因

`.ui-danger-solid` は、管理画面が ui-kit を読まなくなったとき (a274c6b) に色だけの定義として写された。余白・角丸・文字の大きさと太さ・`inline-flex` が無く、
ボタンはブラウザの既定の形のまま赤く塗られていた。同じクラスを単独で使うボタンはどれも同じ状態だった。

## 変えたこと

| 何 | どこ |
| --- | --- |
| `.ui-danger-solid` に `.ui-primary-action` と同じ形 (余白・角丸・文字の大きさと太さ・`inline-flex`・間隔) を足した | `apps/ai-router-admin/src/styles/base.css` |
| 押せないときに hover で色が変わらないよう、hover を `:not(:disabled)` に絞った | 同上 |

直ったボタン: モデルのアンロード (`UnloadDialog.tsx`)・モデルの削除の「それでも削除」(`RemovalDialog.tsx`)・トークンの取り消し (`TokensScreen.tsx`)。

## 確かめたこと

- `tokens.css` と `base.css` だけを読む小さなページで、ダイアログのフッターと同じ並び (キャンセル + 赤いボタン) を headless Chrome で撮り、高さ・角丸・文字がキャンセルとそろうこと、押せないときも同じ形で薄くなることを見た。
- 本物の管理画面 (`e2e/layout.mjs`) では撮っていない。
