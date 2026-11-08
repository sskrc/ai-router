# AI チャットの run_code が走らせる使い捨てコンテナ
# (chat-code-execution-2026-09-24.md)。
#
# 起動側 (サンドボックスの仲立ち ai-chat-sandbox-broker の docker.rs) が
# --runtime runsc (gVisor) / --network none / --read-only / --user 65534:65534 /
# --cap-drop ALL を必ず付けるので、この像自体は「必要なものが入っているだけ」で
# よい。逆に言えば、ここに入れたものがモデルの書いたコードから触れるすべてになる。
# 仲立ちはコードを `timeout --signal=KILL <秒> python3 /workspace/__main__.py` で
# 動かす。これは、ただ回り続けるだけのコードを、仲立ちが落ちていても時間で終わら
# せるため。悪意のあるコードには効かない: gVisor では中から PID 1 (timeout) を
# SIGSTOP で止められ、止まった timeout は何も殺さない。その入れ物を消すのは、次に
# 仲立ちが起きたときの掃除 (docker.rs)。timeout は土台の像の coreutils。
# 書ける場所は /workspace と /tmp のほかに、docker の /dev/shm (64 MiB、読み書き
# できる) がある。
#
# 土台の像はダイジェストで固定する (security-review-2026-10-06.md SR-80)。
# 上げる手順は docs/setup.md の「固定した版とハッシュの更新」。
FROM python:3.13-slim@sha256:bf44cdfcb76cd3b41e879bc058fc37ec5872002ccfde7fcb765e218cde0cd79c

# 日本語のラベルを描く図で豆腐 (□□□) にならないように CJK フォントを入れる。
# matplotlib はフォントを名前で引くので、入れたうえで下の matplotlibrc で指名する。
RUN apt-get update \
    && apt-get install -y --no-install-recommends fonts-noto-cjk \
    && rm -rf /var/lib/apt/lists/*

# 版とハッシュを固定した一覧から、wheel だけで入れる (security-review-2026-10-07.md SC-72)。
# 一覧は pyproject.toml の uv.lock から scripts/hashed-locks.py が書き出す
# (--only-binary :all: も一覧に書いてある)。
COPY requirements.txt /tmp/requirements.txt
RUN pip install --no-cache-dir --root-user-action=ignore \
        --require-hashes --no-deps -r /tmp/requirements.txt \
    && rm /tmp/requirements.txt

# Agg = 画面のない環境で PNG を書くためのバックエンド。
# フォントキャッシュは MPLCONFIGDIR (tmpfs) に作られる。
# MATPLOTLIBRC は明示が要る: matplotlib が黙って読むのは mpl-data の中か
# MPLCONFIGDIR 配下だけで、/etc/matplotlibrc は探しに行かない。指定を忘れると
# 日本語のラベルが豆腐のまま「フォントは入れた」で終わる。
ENV MPLBACKEND=Agg \
    MATPLOTLIBRC=/etc/matplotlibrc \
    PYTHONDONTWRITEBYTECODE=1

# 標準出力は行ごとに書き出す (PYTHONUNBUFFERED は付けない)。gVisor はパイプへの
# 1 回の書き込みを 64 KiB で切って返し、バッファの無い Python の標準出力
# (PYTHONUNBUFFERED=1 の TextIOWrapper) は切られた残りを黙って捨てる
# (gvisor-in-lxd-2026-11-07.md の 6 節)。バッファのある標準出力は残りを書き直す。
# 行ごとにするのは、時間切れで止めた実行でも、そこまでに print した行が届くように
# するため。標準エラーは Python 3.9 から、バッファがあって行ごと。
RUN printf '%s\n' \
        'import sys' \
        'if sys.stdout is not None:' \
        '    sys.stdout.reconfigure(line_buffering=True)' \
    > "$(python3 -c 'import sysconfig; print(sysconfig.get_paths()["purelib"])')/sitecustomize.py"

RUN printf '%s\n' \
        'font.family: sans-serif' \
        'font.sans-serif: Noto Sans CJK JP, DejaVu Sans' \
        'axes.unicode_minus: False' \
        'figure.dpi: 120' \
        'savefig.bbox: tight' \
    > /etc/matplotlibrc

# 実行時は --user 65534:65534 で入る。rootfs は読み取り専用なので、
# 書けるのは tmpfs の /tmp と、作業場所の /workspace (仲立ちが大きさの上限付きの
# tmpfs を bind する) だけ。
WORKDIR /workspace
