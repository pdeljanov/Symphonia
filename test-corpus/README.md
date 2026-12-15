# Test corpus

More than a thousand small audio files: every combination of container, codec, channel count, sample rate, encoder setting and signal that is likely to take a different path through a decoder (and codecs that Symphonia does not decode yet), plus truncated and padded files, chained streams, and files with several tracks or a video track, and a report of how Symphonia decodes them. The report is [FORMATS.md](FORMATS.md).

For every file `symphonia-check --report` decodes the file with Symphonia and with reference decoders (`ffmpeg`, and `flac`, `mpg123` or `oggdec` for the formats they support), compares the output, seeks to 25%, 50%, and 90% of the stream and compares what it decodes there, and times the decode.

| Path | What it is |
|------|------------|
| `files/` | The generated files, grouped by format. They are not committed: `just corpus` creates them, and the pinned `ffmpeg` makes them byte for byte the same every time. |
| `corpus.py`, `cases_*.py`, `model.py` | The list of files: the source signal and the `ffmpeg` arguments of each, split by kind of codec. |
| `process_test_files.py` | `generate`, `check`, `verify`, and `bench`. |
| `tools.lock`, `tools.sh` | The pinned source archives of the reference decoders, and the script that downloads, verifies, and builds them into `tools/bin`. |
| `FORMATS.md` | The generated report. Its header explains every column. It has no timings, so it only changes when decoding changes. |

## Use

From the repository root (needs `just`, `python3`, a C compiler and `make`):

```bash
just corpus           # build the tools if missing, create missing files, rewrite FORMATS.md
just corpus-verify    # like corpus, but fail if FORMATS.md changed (what CI runs)
just corpus-bench     # decode speed of each group, as a multiple of real time
```

A change to a decoder or a demuxer changes the rows of the files it affects. Run `just corpus`, and commit the new `FORMATS.md` with the change.

To add a file, add a case to `corpus.py` and run `just corpus`. After changing a case, run `process_test_files.py generate --force --only <regex>`, because existing files are not recreated.

The generated files make good seeds for the fuzzers in `symphonia/fuzz`, for example `cargo fuzz run demux_wav ../../test-corpus/files/wav-pcm`.

## Known differences from the references

* `ffmpeg` decodes MP2 to 16-bit samples, so MP2 only reaches about 85 dB (`close`).
* The signal to noise ratio of a seek can be low for a few seconds after the seek for codecs with long overlap, so the first 4096 frames are skipped.
