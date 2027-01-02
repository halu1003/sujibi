"""Second set: different speakers, band-limited speech with room echoes.
Use in the benchmark data folder, after preparing the original 60 utterances.
"""
from pathlib import Path
import io
import json

import numpy as np
import pyarrow.parquet as pq
import soundfile as sf
from scipy.signal import butter, sosfilt, resample_poly


def prepare():
    corpus = pq.ParquetFile("test.parquet")
    count = corpus.metadata.num_rows
    initial = {i * count // 60 for i in range(60)}
    people = corpus.read(columns=["client_id"]).column(0).to_pylist()
    seen = {people[i] for i in initial}
    selected = set()
    for j in range(30):
        i = (2 * j + 1) * count // 60 + 5
        while people[i] in seen or i in initial:
            i = (i + 1) % count
        selected.add(i)
        seen.add(people[i])
    assert len(selected) == 30
    out = Path("holdout")
    out.mkdir(exist_ok=True)
    filt = butter(4, (250, 3400), btype="bandpass", fs=16000, output="sos")
    refs = []
    offset = 0
    for batch in corpus.iter_batches(64, columns=["sentence", "audio"]):
        for i in range(batch.num_rows):
            if offset + i not in selected:
                continue
            row = batch.slice(i, 1).to_pylist()[0]
            x, sr = sf.read(io.BytesIO(row["audio"]["bytes"]), dtype="float32")
            if x.ndim == 2:
                x = x.mean(axis=1)
            x = sosfilt(filt, resample_poly(x, 16000, sr))
            room = x.copy()
            for delay, level in [(640, .33), (1456, .20), (2304, .12)]:
                room[delay:] += level * x[:-delay]
            sf.write(out / f"{len(refs)}.wav", room, 16000, subtype="PCM_16")
            refs.append(row["sentence"])
        offset += batch.num_rows
    assert len(refs) == 30
    (out / "refs.json").write_text(json.dumps(refs), encoding="utf-8")


if __name__ == "__main__":
    prepare()
