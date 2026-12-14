set shell := ["bash", "-euo", "pipefail", "-c"]

corpus_dir := "test-corpus"

# Download the reference decoders, create the missing test files, and rewrite test-corpus/FORMATS.md.
corpus: corpus-check

# Download and build the reference decoders (ffmpeg, flac, mpg123, oggdec) into test-corpus/tools/bin if they are missing.
corpus-tools:
    {{corpus_dir}}/tools.sh

# Create the test files that are missing from test-corpus/files.
corpus-generate: corpus-tools
    python3 {{corpus_dir}}/process_test_files.py generate

# Check every test file with symphonia-check and rewrite test-corpus/FORMATS.md.
corpus-check: corpus-generate
    cargo build --release -p symphonia-check
    python3 {{corpus_dir}}/process_test_files.py check

# Fail if test-corpus/FORMATS.md does not match the current results (what CI runs).
corpus-verify: corpus-generate
    cargo build --release -p symphonia-check
    python3 {{corpus_dir}}/process_test_files.py verify

# Print how much faster than real time every group decodes, from the last corpus-check.
corpus-bench: corpus-check
    python3 {{corpus_dir}}/process_test_files.py bench
