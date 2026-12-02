# モデルの切り替えの upstream_error: 分類できずに残したもの

2026-12-02。元の調査は [model-switch-unload-refused-2026-12-02.md](../done/model-switch-unload-refused-2026-12-02.md)。
そこから出た修正 (前のモデルが下りるまで次を読み込ませない) は入った。ここには、同じ期間 (11-29 〜 12-02) のログにあったが、
切り替えのせいか決められなかったものを残す。

## 1. P40 の接続のエラー (6 回)

`qwen3.8-27b` と `gemma-4-12b-p40` (llama-server のルーター `100.123.138.72:8080`、グループ `P40`)。

| 時刻 (JST) | 行 | 上流の言葉 |
| --- | --- | --- |
| 11-29 15:59:19 | qwen3.8-27b | `proxy error: Could not establish connection` |
| 11-29 16:07:41 (2 回) | qwen3.8-27b | `proxy error: Failed to read connection` |
| 11-29 23:00:38 | qwen3.8-27b | `proxy error: Could not establish connection` |
| 11-30 13:48:37 | qwen3.8-27b | `error decoding response body` |
| 12-01 00:38:06 | gemma-4-12b-p40 | `proxy error: Failed to read connection` |

- `proxy error` は、llama-server のルーターが子のインスタンスへ渡せなかったときの言葉。子が落ちたか、まだ立っていない。
- AI-Router のログには、下ろしが成功したときの行が出ない。そのため、直前に P40 のグループで切り替えがあったかが分からない。
- 決めるには、P40 の機械のルーターのログ (同じ時刻の `exited with status`・`cudaMalloc`) が要る。このセッションでは P40 の機械に入っていない。

## 2. 11-30 17:50〜18:05 の V100 の OOM

- music-gen (`aa516b9d…`): `CUDA out of memory … Process 261765 has 12.79 GiB`。image-gen (`79164e32…`): `VRAM grow failed`。
  qwen (Strata): `the engine exited before it was ready` (18:05:35・18:35:21)。
- 直前に、AI-Router が下ろしたログも断られたログも無い。12.79 GiB を持っていたプロセスが何か、分からない。
- Strata の起動中の `loaded: false` (元の調査の型 B) と同じ形の可能性はある。ただし、この時刻の V100 のログ (`server.out` には時刻が無い) で確かめていない。

## 3. AI サービスの下ろしは「断った」と「つながらない」を分けない

- `gpu_group::unload_service` は、失敗をログに出して先へ進む (`unload-every-model-2026-11-30.md` の決め)。
  答えが「処理中」と「つながらない」を分けていないので、今回の LLM と同じ扱い (下りるまで待つ) にはしなかった。
- 11-30 21:35:53 の ComfyUI (image-gen) の起動の失敗は、Strata の `409` のあとに起きた。こちらは LLM の側の修正で直る型。
  サービスの側が下りずに次が来る型が実際に起きたかは、2 と合わせて調べる。
