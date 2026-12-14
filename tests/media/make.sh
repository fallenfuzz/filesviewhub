#!/usr/bin/env bash
# Makes the small Video and Audio files the Linux AppImage's player check plays
# (scripts/linux-player.mjs): 2 s of a test picture and a tone in each container and codec the
# AppImage's GStreamer plugins are there for. Uses the bundled FFmpeg of the Linux build folder
# (scripts/linux.sh fills it); its encoders are LGPL or BSD (OpenH264, Kvazaar). Run from WSL:
#   bash tests/media/make.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tools=${FVH_LINUX_STAGE:-$HOME/.cache/fvh-linux}/app/tools/ffmpeg
ff() { LD_LIBRARY_PATH="$tools/lib" "$tools/bin/ffmpeg" -hide_banner -loglevel error -y "$@"; }
pic=(-f lavfi -i testsrc2=size=160x96:rate=25:duration=2)
tone=(-f lavfi -i sine=frequency=440:sample_rate=48000:duration=2)
meta=(-map_metadata -1 -fflags +bitexact -flags:v +bitexact -flags:a +bitexact)
cd "$here"
ff "${pic[@]}" "${tone[@]}" "${meta[@]}" -c:v libopenh264 -b:v 100k -c:a aac -b:a 48k -movflags +faststart h264-aac.mp4
ff "${pic[@]}" "${tone[@]}" "${meta[@]}" -c:v libkvazaar -b:v 100k -tag:v hvc1 -c:a aac -b:a 48k -movflags +faststart hevc-aac.mp4
ff "${pic[@]}" "${tone[@]}" "${meta[@]}" -c:v libopenh264 -b:v 100k -c:a aac -b:a 48k h264-aac.mkv
ff "${pic[@]}" "${tone[@]}" "${meta[@]}" -c:v libvpx-vp9 -b:v 100k -c:a libopus -b:a 48k vp9-opus.webm
ff "${tone[@]}" "${meta[@]}" -c:a libmp3lame -b:a 64k mp3.mp3
ff "${tone[@]}" "${meta[@]}" -c:a aac -b:a 48k aac.m4a
ff "${tone[@]}" "${meta[@]}" -c:a libopus -b:a 32k opus.opus
ff "${tone[@]}" "${meta[@]}" -c:a libvorbis -b:a 48k vorbis.ogg
ff "${tone[@]}" "${meta[@]}" -ar 22050 -c:a flac flac.flac
ff "${tone[@]}" "${meta[@]}" -ar 8000 -c:a pcm_s16le wav.wav
ls -l "$here"
