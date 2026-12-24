#!/usr/bin/env bash
# Steam Audio 4.8.1 の wasm 版 libphonon.a が必要とし、SDK に入っていない PFFFT と libmysofa をビルドする。
# 使い方: build-deps.sh <作業ディレクトリ>（emcmake と cmake が PATH に要る）
# 版と flag は Steam Audio v4.8.1 の core/build/dependencies.json の wasm の設定に合わせてある。
set -euo pipefail

work="${1:?作業ディレクトリを指定してください}"
mkdir -p "$work/lib"
work="$(cd "$work" && pwd)"

fetch() { # <名前> <URL> <commit>
  if [[ ! -d "$work/$1/.git" ]]; then
    git init -q "$work/$1"
  fi
  git -C "$work/$1" fetch -q --depth 1 "$2" "$3"
  git -C "$work/$1" checkout -q --detach "$3"
}

fetch pffft https://github.com/marton78/pffft.git e0bf595c98ded55cc457a371c1b29c8cab552628
fetch mysofa https://github.com/hoene/libmysofa.git dd315a8ec1fee7193d40e4a59b12c5590a4a918c

simd="-O3 -msimd128 -mfpu=neon -D__arm__=1"

# PFFFT は CMake 2.8 向けに書かれていて、CMake 4 は最低の版を 3.5 と指定しないと受け付けない。
emcmake cmake -S "$work/pffft" -B "$work/build-pffft" -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_POLICY_VERSION_MINIMUM=3.5 \
  -DEMSCRIPTEN_SYSTEM_PROCESSOR=armv7l \
  -DPFFFT_USE_TYPE_DOUBLE=OFF -DPFFFT_USE_FFTPACK=OFF \
  -DPFFFT_USE_BENCH_GREEN=OFF -DPFFFT_USE_BENCH_KISS=OFF -DPFFFT_USE_BENCH_POCKET=OFF \
  "-DCMAKE_C_FLAGS=$simd -DPFFFT_ENABLE_NEON=1" "-DCMAKE_CXX_FLAGS=$simd -DPFFFT_ENABLE_NEON=1"
cmake --build "$work/build-pffft" --target PFFFT

# zlib は Emscripten の port を使う。Steam Audio の固定版とは違うが、SOFA ファイルを読まない限り使われない。
emcmake cmake -S "$work/mysofa" -B "$work/build-mysofa" -DCMAKE_BUILD_TYPE=Release \
  -DEMSCRIPTEN_SYSTEM_PROCESSOR=arm -DBUILD_SHARED_LIBS=FALSE -DBUILD_TESTS=FALSE \
  -DWIN32=1 -DZLIB_INCLUDE_DIR="$work" -DZLIB_LIBRARY=z \
  "-DCMAKE_C_FLAGS=$simd -D__linux__ -sUSE_ZLIB=1"
cmake --build "$work/build-mysofa" --target mysofa-static

find "$work/build-pffft" -name 'libpffft.a' -exec cp {} "$work/lib/" \;
find "$work/build-mysofa" -name 'libmysofa.a' -exec cp {} "$work/lib/" \;
ls -l "$work/lib"
