#!/usr/bin/env bash
# Standalone host smoke test. No Android SDK, game assets or Cargo dependencies.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
for file in "$root"/vendor/libgsm/src/*.c; do
    cc -O2 -fwrapv -DWAV49 -DSASR -DNeedFunctionPrototypes=1 -DNDEBUG \
        -I"$root/vendor/libgsm/inc" -c "$file"
done
ar rcs libtouchhle_gsm.a ./*.o
cat > harness.rs <<RUST
mod symphonia_formats {
    pub struct SymphoniaDecodedToPcm {
        pub bytes: Vec<u8>,
        pub sample_rate: u32,
        pub channels: u32,
    }
}
#[path = "$root/src/audio/gsm_wav.rs"]
mod gsm_wav;
#[path = "$root/src/audio/pcm_conversion.rs"]
mod pcm_conversion;
#[path = "$root/src/frameworks/foundation/number_format.rs"]
mod number_format;
#[path = "$root/src/frame_timing.rs"]
mod frame_timing;
RUST
rustc --edition 2021 --test harness.rs -L native="$tmp" -l static=touchhle_gsm -o gsm-tests
./gsm-tests
