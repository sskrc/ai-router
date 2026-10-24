"""I3, a dubbing prototype (chat-features-2026-10-22.md I3; dubbing-prototype-2026-10-24.md).

A made-up "film" (cues of speech over a chord bed) is separated (UVR-MDX-NET
through the real separator engine), its cues are read again by Kokoro, each fitted
to its slot (speed up to 1.3, then the next cue is delayed), and mixed over the
instrumental; everything is timed. Not part of the service and not run by CI.

    python -I dub_prototype.py <apps/ai-worker> <AI_MODEL_DIR with kokoro/unidic/separator> <output dir>

run with the hashed list's venv.
"""
import json, os, shutil, sys, time, wave, io
from pathlib import Path
import numpy as np

worker, models, out_dir = sys.argv[1:4]
os.environ["AI_MODEL_DIR"] = models
os.environ["CUDA_VISIBLE_DEVICES"] = ""
os.environ["FS_AI_INTERNAL_API_TOKEN"] = "x"
sys.path.insert(0, worker)
out = Path(out_dir); out.mkdir(parents=True, exist_ok=True)
import tts_worker, separator_worker

KOKORO_RATE = 24000
VOICE = "jf_alpha"


def read_wav(data: bytes):
    with wave.open(io.BytesIO(data)) as w:
        raw = np.frombuffer(w.readframes(w.getnframes()), dtype="<i2").astype(np.float32) / 32768
        return raw.reshape(-1, w.getnchannels()), w.getframerate()


def write_wav(path, samples, rate):
    pcm = (np.clip(samples, -1, 1) * 32767).astype("<i2")
    with wave.open(str(path), "wb") as w:
        w.setnchannels(pcm.shape[1]); w.setsampwidth(2); w.setframerate(rate); w.writeframes(pcm.tobytes())


def resample(x, src, dst):
    if src == dst:
        return x
    n = int(round(len(x) * dst / src))
    return np.stack([np.interp(np.linspace(0, len(x) - 1, n), np.arange(len(x)), x[:, c]) for c in range(x.shape[1])], axis=1)


def speak(text, speed):
    t = time.time()
    audio, rate = read_wav(tts_worker.tts_runtime.speak(text, VOICE, speed))
    return audio[:, 0], time.time() - t


# --- The "film": original lines at fixed cues, over a chord bed ---------------
cues = [  # start, slot (the original line's room), original text, the dub's text
    (1.0, 3.2, "ねえ、今日はどこへ行く予定ですか。", "今日はどこに出かけるつもりなのか教えてください。"),
    (5.0, 2.6, "駅の近くで食事をしましょう。", "駅前で食事にしましょう。"),
    (8.5, 3.0, "それはいい考えですね。", "それはとても素晴らしい考えだと思いますし、ぜひそうしたいです。"),
    (12.5, 3.4, "雨が降るかもしれないから、傘を持っていきます。", "傘を持ちます。"),
    (17.0, 2.4, "分かりました。", "ご心配なく、お話の内容はすべて理解いたしました。"),
    (20.5, 3.6, "では、六時に改札の前で待ち合わせましょう。", "それでは夕方の六時に、改札口の前で落ち合うことにしましょう。"),
    (25.0, 2.8, "楽しみにしています。", "お会いできるのを心から楽しみにしております、ありがとうございます。"),
    (29.0, 2.0, "また後で。", "また後ほどお会いしましょう。"),
]
total = 33.0
log = {"cues": []}

t0 = time.time()
bed_rate = 44100
t_axis = np.arange(int(total * bed_rate)) / bed_rate
chord = sum(np.sin(2 * np.pi * f * t_axis) for f in (220, 277.2, 329.6)) * 0.08
bed = np.stack([chord, chord * 0.9], axis=1).astype(np.float32)
film = bed.copy()
original_lengths = []
for start, slot, original, _ in cues:
    voice, took = speak(original, 1.0)
    original_lengths.append(len(voice) / KOKORO_RATE)
    v = resample(voice[:, None], KOKORO_RATE, bed_rate)[:, 0] * 0.9
    at = int(start * bed_rate)
    film[at:at + len(v), 0] += v[: len(film) - at]
    film[at:at + len(v), 1] += v[: len(film) - at]
write_wav(out / "film.wav", film, bed_rate)
log["film_built_s"] = round(time.time() - t0, 1)
log["original_line_lengths_s"] = [round(x, 2) for x in original_lengths]

# --- Separation (the real engine process) ------------------------------------
runtime = separator_worker.separator_runtime
job_dir = separator_worker.new_job_dir()
shutil.copy(out / "film.wav", job_dir / "input.wav")
model, stems = separator_worker.check_options({"model": "UVR-MDX-NET-Inst_HQ_3"})
t = time.time()
job = runtime.create(model, stems, job_dir / "input.wav")
while job.state in ("queued", "running"):
    time.sleep(0.5)
log["separation_s"] = round(time.time() - t, 1)
log["separation_state"] = job.state
if job.state != "done":
    print(json.dumps(log, indent=1)); sys.exit(1)
vocals, vr = read_wav(next(o["path"] for o in job.outputs if o["name"] == "vocals").read_bytes())
inst, ir = read_wav(next(o["path"] for o in job.outputs if o["name"] == "instrumental").read_bytes())
runtime.delete(job.id)
shutil.copy  # (stems stay in memory; the job's files are gone)
n = min(len(vocals), len(inst), len(film))


def rms_db(x):
    return round(20 * np.log10(max(float(np.sqrt(np.mean(np.square(x)))), 1e-9)), 1)


# How much of the voice is left in the instrumental, and of the bed in the vocals.
speech_mask = np.zeros(n, bool)
for start, slot, _, _ in cues:
    speech_mask[int(start * bed_rate): int((start + slot) * bed_rate)] = True
log["leakage"] = {
    "voice_left_in_instrumental_db_vs_film_in_speech": round(rms_db(inst[:n][speech_mask]) - rms_db(film[:n][speech_mask]), 1),
    "instrumental_vs_bed_in_gaps_db": round(rms_db(inst[:n][~speech_mask]) - rms_db(bed[:n][~speech_mask]), 1),
}

# --- The dub: fit each cue, delay the next when it overruns ------------------
GAP = 0.15          # the smallest pause kept between two dubbed lines
MAX_SPEED = 1.3
dub = np.zeros(int(total * bed_rate) + 20 * bed_rate, np.float32)
clock = 0.0          # where the last dubbed line ended
synth_total = 0.0
for index, (start, slot, original, text) in enumerate(cues):
    voice, took = speak(text, 1.0)
    synth_total += took
    length = len(voice) / KOKORO_RATE
    speed, resynthesized = 1.0, False
    if length > slot:
        speed = min(MAX_SPEED, round(length / slot + 0.005, 2))
        voice, took = speak(text, speed)
        synth_total += took
        resynthesized = True
        fitted = len(voice) / KOKORO_RATE
    else:
        fitted = length
    begin = max(start, clock + GAP)
    delay = begin - start
    end = begin + fitted
    clock = end
    v = resample(voice[:, None], KOKORO_RATE, bed_rate)[:, 0]
    at = int(begin * bed_rate)
    dub[at:at + len(v)] += v
    log["cues"].append({
        "slot_s": slot, "dub_text_chars": len(text), "natural_s": round(length, 2), "speed": speed,
        "fitted_s": round(fitted, 2), "fits_slot": fitted <= slot + 0.05, "starts_late_by_s": round(delay, 2),
        "ends_after_slot_by_s": round(max(0.0, end - (start + slot)), 2),
        "synth_s": round(took, 1),
    })
log["synthesis_total_s"] = round(synth_total, 1)
voice_seconds = sum(c["fitted_s"] for c in log["cues"])
log["synthesis_realtime_factor"] = round(synth_total / max(voice_seconds, 1e-9), 2)
log["max_delay_s"] = max(c["starts_late_by_s"] for c in log["cues"])
log["film_s"] = total
log["dub_ends_s"] = round(clock, 2)

# Mix: the instrumental ducked 4 dB under the voice, the voice on top.
dub_len = int(clock * bed_rate) + bed_rate
mix_len = max(n, dub_len)
mix = np.zeros((mix_len, 2), np.float32)
mix[:n] = inst[:n]
active = np.abs(dub[:mix_len]) > 0.01
envelope = np.convolve(active.astype(np.float32), np.ones(2205, np.float32) / 2205, mode="same")
duck = 1.0 - 0.37 * np.clip(envelope * 3, 0, 1)
mix *= duck[:, None]
mix[:, 0] += dub[:mix_len] * 0.9
mix[:, 1] += dub[:mix_len] * 0.9
log["mix_peak"] = round(float(np.max(np.abs(mix))), 3)
log["mix_clipped_samples"] = int(np.sum(np.abs(mix) > 1.0))
write_wav(out / "dub.wav", mix, bed_rate)
log["total_wall_s"] = round(time.time() - t0, 1)
print(json.dumps(log, ensure_ascii=False, indent=1))
(out / "result.json").write_text(json.dumps(log, ensure_ascii=False, indent=1))
