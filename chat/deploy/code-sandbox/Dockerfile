# AI チャットの run_code が走らせる使い捨てコンテナ
# (chat-code-execution-2026-09-24.md)。
#
# 起動側 (common/code_sandbox.rs) が --network none / --read-only /
# --user 65534:65534 / --cap-drop ALL を必ず付けるので、この像自体は
# 「必要なものが入っているだけ」でよい。逆に言えば、ここに入れたものが
# モデルの書いたコードから触れるすべてになる。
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
    PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1

RUN printf '%s\n' \
        'font.family: sans-serif' \
        'font.sans-serif: Noto Sans CJK JP, DejaVu Sans' \
        'axes.unicode_minus: False' \
        'figure.dpi: 120' \
        'savefig.bbox: tight' \
    > /etc/matplotlibrc

# 実行時は --user 65534:65534 で入る。rootfs は読み取り専用なので、
# 書けるのは tmpfs の /tmp と bind mount の /workspace/out だけ。
WORKDIR /workspace
