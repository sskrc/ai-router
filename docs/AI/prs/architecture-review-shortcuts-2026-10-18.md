# キーボードを 1 つのディスパッチャにまとめた (段 W8、2026-10-18)

方針: [architecture-review-2026-10-16.md](../plan/open/architecture-review-2026-10-16.md) の段 W8 (AR-92)。前の段: `architecture-review-stage-hooks-2026-10-18.md`。

キーボードの単一のディスパッチャ (`src/shortcuts/`) は、エクスプローラとプレビューしか覆っていなかった。

- **window と document の keydown が 11 か所あった**。写真の 6 か所 (地図の範囲・重複の削除・人物の統合・人物のフォルダ・日付の選択・人物の絞り込み)、サイドバーの利用者のメニュー、MIDI の再生器、メディアの情報の欄、右クリックのメニュー、アプリのページの拡大の抑止。どれも、ダイアログが開いているかを自分で決めていた。
- **モーダルがキーボードを持つ仕組みが 5 通りあった**。モーダルの中の `ShortcutModalScope`、親が開いているモーダルを列挙する (`FileExplorer` の 3 つと、プレビューの「保存せずに閉じるか」)、window の keydown、要素の onKeyDown。共有の枠 `NestedModalShell` と `ConfirmDialog` を含む 11 の部品はどれも持たず、Escape はその下へ抜けた。プレビューの上で開いたダイアログ (変換・高解像度化・電話の情報の欄など) では、Escape でプレビューごと閉じた。
- **player のスコープは名前だけだった**。行は全部 `reference` (ヘルプの表示用) で、キーは各プレイヤーの root の onKeyDown が手で照合していた。全画面の Space は、プレビューが `.mid` を名指しして譲っていた (`.midi` と MusicXML の再生器は名指しの外)。
- **行の無いスコープ** `photos` と `chat` が宣言だけ残り、全体を覆っているように見せていた。

## 変えたこと

- **ダイアログは `useModalLayer` がキーボードを持つ** (`hooks/useModalLayer.ts`)
  - 層が開いている間、排他の `modal` スコープを登録する。下の画面 (プレビュー・エクスプローラ・アプリ) にはキーが届かない。`onEscape` を渡せば、Escape でそれを呼ぶ。
  - 層を使う 26 ファイルのダイアログは、何も書かずにキーボードを持つ。親の列挙 (`FileExplorer` と、プレビューの `guard.escapeModal`) と、ダイアログの中の `ShortcutModalScope` は消した。
  - Escape で何をするかは、どのダイアログも、背景を押したとき (無ければ「キャンセル」) と同じにした。`ConfirmDialog`・`NestedModalShell` は処理中でなければ閉じ、上書きの確認はキャンセル、「保存せずに閉じるか」は保存の途中でなければ問いだけを閉じる。前は Escape の効かなかった 11 の部品 (2 つの共有の枠・ACL・上書きの確認・変換・高解像度化・UTAU の変換・アルバムの共有と追加・写真の設定・電話の情報の欄) も閉じるようになった。番人: `modalDialogs.test.ts` が、`onEscape` も `keyboard: false` も渡さない `useModalLayer` を落とす。
  - プレビューのオーバーレイは自分の排他の `preview` スコープでキーを受けるので、層はキーボードを取らない (`keyboard: false`)。
  - 同じ優先度のスコープは、後から**有効になった**ものが勝つ (前はマウントの順)。ずっとマウントされているダイアログが、後から別のダイアログの上で開いても Escape を受ける。
  - 人物のフォルダは、削除の確認とフォルダの 2 つの層がそれぞれの Escape を持つ (確認を閉じる / 名前の変更をやめる → フォルダを閉じる)。保存中は何もしない。IME の変換を取り消す Escape は、前と同じくディスパッチャが欄に譲る。
- **メニューとポップオーバーは `<ShortcutModalScope onClose>`**: サイドバーの利用者のメニュー、右クリックのメニュー、人物の絞り込み、日付の選択。外を押すと閉じる処理 (pointerdown) はそのまま。
- **player のスコープを本物にした** (`Viewers/Common/mediaShortcuts.ts` の `usePlayerShortcuts`)
  - 行から `reference` を外し、YouTube 風のキーを registry の行で引く (`whenFocused: 'controls'`、送り続けるキーは `repeatable`)。速度は物理キー `Shift+Comma`・`Shift+Period` で書けるようにした (`keys.ts`)。
  - 動画と音声のプレイヤーは root を渡し、フォーカスがプレイヤーの中にある間だけ答える。プレイヤーのボタンの Space と、スライダーの矢印・Home・End は、そのコントロールに譲る (手での照合の決まりと同じ)。
  - MIDI の再生器は window の keydown をやめ、表示している間 (`compact` でないとき) Space で再生する。プレビューの `.mid` の名指しは消し、プレビューの Space は「プレイヤーが答えなかったら握りつぶす」だけになった。
  - 手での照合 `handleMediaShortcutKey` は消した。
- **`photos`・`chat` のスコープを消した**。
- **ページの拡大のキー** (Ctrl/Cmd と + - 0) の抑止は、`App` の listener からディスパッチャの capture に移した (`isBrowserZoomShortcut` は `keys.ts`)。ホイールとジェスチャの抑止は `App` に残る (キーボードではない)。
- **ESLint**: `src/shortcuts/` の外で `addEventListener('keydown'|'keyup'|'keypress')` と `onkeydown` などへの代入を禁じた。要素の React の onKeyDown (フォーカスのある部品の自分のキー) は対象外。

## 残したもの

- プレイヤーにフォーカスが無いとき、全画面の Space はプレビューが握りつぶすだけ (ページが動かないように)。動画と音声のプレイヤーは開いたときに自分の root にフォーカスを置く。
- エクスプローラの一覧の矢印などは、一覧の onKeyDown が受け、registry の `reference` の行がヘルプに出す (フォーカスのある部品の自分のキー)。

## 確かめたこと

- tsc・eslint・vitest (203 ファイル・1,845 件) が通った。
- 足した試験:
  - `useModalLayer`: 開いている間は下のスコープのキーが届かず Escape が `onEscape` に行き、閉じると戻る。ずっとマウントされている層が後から開くと Escape を受ける (有効になった順の付け直しを外すと落ちることを確かめた)。`keyboard: false` の層は取らない。
  - `usePlayerShortcuts`: フォーカスがプレイヤーにあるとプレビューより先に答え (Space・l・数字・Shift+.)、矢印はファイルの送りに残る。フォーカスが外ならプレビューが Space を受ける。ボタンの Space とスライダーの矢印・Home は譲る。配列で記号の位置に文字が来るときは速度を変えない。
  - ESLint の規則が `src/components` の keydown に当たり、`src/shortcuts` には当たらない。
- 画面の台本 (e2e) 4 系統の 40 件が通った。足した台本:
  - `player-keys` (プレビュー): 動画を開くとフォーカスがプレイヤーにあり、`k` で再生と一時停止、Escape でプレビューが閉じる。MIDI は Space で再生と停止。
  - `people-drop` (写真) の続き: 人物のフォルダで削除の確認を開いて Escape → 確認だけ閉じる、名前の変更で Escape → 変更だけやめる、もう一度 Escape → フォルダが閉じる。
  - 前からある `dialog-owns-keys` (共有のダイアログの下で F2 が名前の変更を開かない)・`dirty-close` (「保存せずに閉じるか」で Escape は問いだけを閉じる)・`model-menu-escape-in-preview` も通った。
- 画面の比較 (e2e): 動画・音声・MIDI・メニュー・ダイアログ・写真の人物と日付と地図・ショートカットの一覧など 46 場面で、前の版と差は 0 だった。`ph-person` は前の版でも準備の条件が満たされずに落ち、`ex-preview-face-menu` は両方で落ちる (どちらもこの変更の前から)。
