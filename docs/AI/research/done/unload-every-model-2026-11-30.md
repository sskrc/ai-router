# Haru と YuE2 が下りない (2026-11-30)

方針は [unload-every-model-2026-11-30.md](../../plan/done/unload-every-model-2026-11-30.md)。修正は [unload-every-model-2026-11-30.md](../../prs/unload-every-model-2026-11-30.md)。

## 頼まれたこと

- 「音声対話の Haru も、ほかのモデルが使うときにはアンロードするように」
- 「YuE2 もアンロードできない。すべてアンロードできないと困る」

## 見たもの (`ai-router-dev`、2026-11-30)

- 行の表: グループ `V100` に `haru-server` (`:8999`)・`music-gen` (`:18500`。YuE2-V100、ComfyUI の上の YuE2)・`image-gen`・`hyperflow`・`trellis2`・`strata` の 3 行・`openai` の 3 行 (`router_mode`)。`yue2-turbo` の行は**無い**。利用者の言う「YuE2」は `music-gen` の行。
- `/etc/ai-router/ai-router.toml` に `[groups.V100]` は無く、V100 の量は分からない。LLM の大きさも分からないので、このグループは「1 つずつ」(他のモデルが使われると、使われていないモデルを全部下ろす)。
- ルーターは今日 4 回再起動している (`journalctl -u ai-router`)。アービターの表はメモリだけにある。
- バックエンドは下ろせる: `POST /api/ai/unload` を YuE2-V100 に送ると `200` で、`/api/ai/status` が `loaded: false`・`vram_bytes: null` になった (7.7 GB が載って使われていなかった)。haru-server の `POST /unload` も `200` (そのときは載っていなかった)。

## 壊れていたところ

1. **管理画面の「アンロード」が LLM の行しか受けない。** 「状態」の GPU の欄は、表の全部のモデルに「アンロード」を出す。押すと `POST /admin/endpoints/unload` が呼ばれるが、`unload_endpoint` は LLM の行でなければ「この行はモデルを持つ LLM の行ではないため、アンロードの対象ではありません。」と答えて何もしない。Haru・YuE2 (`music-gen`) はここで止まる。`admin-api.md` §6.2 は「AI サービスなど」も下ろすと書いていた (文書と実装がずれていた)。
2. **独自 API のエンジン (haru-server・TripoSR・HyperFlow・`tts-wrapper`) の「載っている」が表に入らない。** VRAM の巡回 (`vram.rs::measure_seen`) は、`/api/ai/status` で話すサービスと Strata・ルーターモードの llama-server には `observe_loaded`/`forget_unloaded` をするが、独自 API のエンジンには大きさ (`observe_size`) しか伝えない (TRELLIS.2 の「下りた」だけは伝える)。表に入るのは、ルーターを通した利用 (対話など) のときだけ。だから、
   - ルーターの再起動の前から載っていた Haru は、表に無いので、他のモデルのために下ろされない。
   - 下ろす要求を haru-server が断る (`409`) か応えないと、`Evicting::finish` が表から外すのに、Haru は載ったまま。次の巡回も入れ直さないので、そのあとは二度と下ろされない。
3. **下ろす要求の失敗が黙って捨てられる。** `gpu_group::unload_service` は結果を捨て、ログにも出さない。2 が起きても見えない。

## 壊れていなかったところ

- `music-gen` (YuE2-V100) は `/api/ai/status` で話すので、巡回が表に入れ、他のモデルが使われると `POST /api/ai/unload` で下ろされる (自動の側は動く)。利用者が困ったのは 1 (手で下ろせない) のほう。
- 対話の最中の Haru は、利用を持ち続けるので下ろされない。これは決まり (使っているモデルは下ろさない) のとおり。
- `yue2-turbo` (YuE2-Turbo の API そのもの) は、上流に下ろす道が無く、`can_unload: false` でグループを 1 つ占める (`needs_group_alone`)。ルーターでは下ろせない。
