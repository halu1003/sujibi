"""Run in a scratch directory. See BENCHMARK.md for inputs. Not part of the app."""
import io
import json
import sys
import time
import unicodedata
from pathlib import Path


def prepare():
    import pyarrow.parquet as pq
    import soundfile as sf
    from scipy.signal import resample_poly

    table = pq.ParquetFile("test.parquet")
    n = table.metadata.num_rows
    keep = {i * n // 60 for i in range(60)}
    refs, speakers = [], set()
    offset = 0
    for batch in table.iter_batches(64, columns=["sentence", "audio", "client_id"]):
        for i in range(batch.num_rows):
            if i + offset not in keep:
                continue
            row = batch.slice(i, 1).to_pylist()[0]
            x, sr = sf.read(io.BytesIO(row["audio"]["bytes"]), dtype="float32")
            if x.ndim > 1:
                x = x.mean(axis=1)
            sf.write(f"{len(refs)}.wav", resample_poly(x, 16000, sr), 16000)
            refs.append(row["sentence"])
            speakers.add(row["client_id"])
        offset += batch.num_rows
    print(n, len(refs), len(speakers))
    Path("refs.json").write_text(json.dumps(refs))
    import wave
    def read(index):
        with wave.open(f"{index}.wav") as f:
            return f.readframes(f.getnframes())
    def write(name, data):
        with wave.open(name+".wav", "wb") as f:
            f.setparams((1, 2, 16000, 0, "NONE", "not compressed"))
            f.writeframes(data)
    write("silence", bytes(64000))
    write("speech", b"".join(read(i)+bytes(16000) for i in [0, 20, 30])+read(50))


def run(name):
    import sherpa_onnx as so
    import soundfile as sf
    import numpy as np

    begin = time.perf_counter()
    if name == "sense":
        model = so.OfflineRecognizer.from_sense_voice(
            model="sense-model.int8.onnx", tokens="sense-tokens.txt",
            language="zh", use_itn=True, num_threads=2)
    elif name == "para":
        model = so.OnlineRecognizer.from_paraformer(
            encoder="para-encoder.int8.onnx", decoder="para-decoder.int8.onnx",
            tokens="para-tokens.txt", num_threads=2)
    elif name in ("zip", "zip_beam"):
        d = "sherpa-onnx-streaming-zipformer-bilingual-zh-en-2023-02-20/"
        model = so.OnlineRecognizer.from_transducer(
            **{k: d + k + "-epoch-99-avg-1" + (".int8" if name == "zip" or k=="encoder" else "") + ".onnx" for k in ["encoder", "decoder", "joiner"]},
            decoding_method="greedy_search" if name=="zip" else "modified_beam_search",
            tokens=d + "tokens.txt", num_threads=2)
    print(name, "init", time.perf_counter() - begin, flush=True)
    total = elapsed = 0
    results = []
    for i in range(60):
        x, sr = sf.read(f"{i}.wav", dtype="float32")
        total += len(x) / sr
        start = time.perf_counter()
        s = model.create_stream()
        if name == "sense":
            s.accept_waveform(sr, x)
            model.decode_stream(s)
            hyp = s.result.text
        else:
            for j in range(0, len(x), 1600):
                s.accept_waveform(sr, x[j:j+1600])
                while model.is_ready(s):
                    model.decode_stream(s)
            s.accept_waveform(sr, np.zeros(12800, np.float32))
            s.input_finished()
            while model.is_ready(s):
                model.decode_stream(s)
            hyp = model.get_result(s)
        elapsed += time.perf_counter() - start
        results.append(hyp)
        if i % 10 == 0:
            print(i, round(elapsed, 3), ascii(hyp), flush=True)
    print(name, total, elapsed, elapsed / total)
    Path(name+".json").write_text(json.dumps(results))


def distance(a, b):
    prev = list(range(len(b)+1))
    for i, x in enumerate(a, 1):
        row = [i]
        for j, y in enumerate(b, 1):
            row.append(min(row[-1]+1, prev[j]+1, prev[j-1]+(x != y)))
        prev = row
    return prev[-1]


def score(names):
    import jieba
    from opencc import OpenCC
    cc = OpenCC("t2s")
    def read(name):
        if name.startswith("eval-"):
            lines = Path(name + ".hyp").read_text(encoding="utf-8").splitlines()
        else:
            lines = json.loads(Path(name+".json").read_text())
        for text in lines:
            norm = cc.convert(unicodedata.normalize("NFKC", text).lower())
            yield "".join(c for c in norm if c.isalnum())
    for name in names:
        pairs = list(zip(read("refs"), read(name), strict=True))
        for unit, tok in [("CER", list), ("WER", lambda s: jieba.lcut(s, HMM=False))]:
            counts = [(distance(tok(a), tok(b)), len(tok(a))) for a, b in pairs]
            errors, size = map(sum, zip(*counts))
            print(name, unit, errors, size, errors / size)


if __name__ == "__main__":
    arg = sys.argv[1]
    if arg == "prepare":
        prepare()
    elif arg == "score":
        score(sys.argv[2:])
    else:
        run(arg)
