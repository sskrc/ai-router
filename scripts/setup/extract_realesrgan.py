#!/usr/bin/env python3
"""Real-ESRGAN ncnn-vulkan の zip からバイナリとモデル (*.bin / *.param / *.md) を取り出す。
使い方: python3 scripts/setup/extract_realesrgan.py <zip> <バイナリ出力先> <モデル出力ディレクトリ>

ai-router-setup.sh から呼ばれる (元は同スクリプト内のヒアドキュメント)。
"""
import pathlib
import sys
import zipfile

archive = pathlib.Path(sys.argv[1])
binary = pathlib.Path(sys.argv[2])
model_dir = pathlib.Path(sys.argv[3])
binary.parent.mkdir(parents=True, exist_ok=True)
model_dir.mkdir(parents=True, exist_ok=True)

with zipfile.ZipFile(archive) as zf:
    for info in zf.infolist():
        if info.is_dir():
            continue
        name = pathlib.Path(info.filename).name
        if not name:
            continue
        data = zf.read(info)
        if name == "realesrgan-ncnn-vulkan":
            binary.write_bytes(data)
        elif name.endswith((".bin", ".param", ".md")):
            (model_dir / name).write_bytes(data)
