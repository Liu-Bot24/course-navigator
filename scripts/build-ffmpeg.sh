#!/usr/bin/env bash
# Run by build-ffmpeg.mjs in a private build directory with verified inputs.
set -euo pipefail
export LC_ALL=C
# MPEG-TS needs video decoders to discover dimensions before stream copy.
flags=(
  --disable-autodetect --disable-gpl --disable-nonfree --disable-version3
  --enable-shared --disable-static --disable-debug --disable-doc --disable-ffplay
  --disable-avdevice --disable-swscale --enable-network
  --disable-everything --enable-small --enable-zlib --enable-libxml2 --enable-libmp3lame
  --enable-protocol=file,pipe,fd,http,https,httpproxy,tcp,tls,crypto,data,concat,concatf,subfile
  --enable-demuxer=mov,matroska,avi,asf,flv,live_flv,mpegps,mpegts,mpegtsraw,hls,dash,concat,webvtt,srt,ass,subviewer,microdvd,aac,ac3,eac3,dts,mp3,ogg,flac,wav,w64,aiff,caf,pcm_s16le,amr,ape,loas
  --enable-muxer=mp4,mov,ipod,matroska,webm,avi,asf,mpegts,hls,dash,segment,webvtt,srt,ass,adts,ac3,eac3,mp3,ogg,opus,flac,wav,pcm_s16le,null
  --enable-decoder=h264,hevc,mpeg2video,aac,aac_latm,alac,ac3,eac3,dca,mp1,mp2,mp3,mp3float,opus,vorbis,flac,wmav1,wmav2,wmapro,wmalossless,amrnb,amrwb,ape,adpcm_ima_wav,adpcm_ms,pcm_*,ass,ssa,movtext,srt,subrip,webvtt,text,microdvd,subviewer
  --enable-encoder=pcm_s16le,libmp3lame,aac,webvtt,srt,subrip,ass,movtext
  --enable-parser=aac,aac_latm,ac3,dca,mpegaudio,opus,vorbis,flac,h264,hevc,av1,vp8,vp9,mpeg4video,mpegvideo,vc1
  --enable-bsf=aac_adtstoasc,extract_extradata,h264_mp4toannexb,hevc_mp4toannexb,av1_frame_merge,av1_frame_split,vp9_superframe,vp9_superframe_split,opus_metadata,setts,mp3_header_decompress,null,filter_units
  --enable-filter=aresample,aformat,anull,atrim,asetpts,asplit,volume,concat
)
case "$(uname -s)" in
  Darwin)
    lame="$(brew --prefix lame)"
    sdk="$(xcrun --show-sdk-path)"
    # Use the SDK library, never a Homebrew libxml2 with unbundled dependencies.
    export PKG_CONFIG_LIBDIR="$PWD"
    unset PKG_CONFIG_PATH
    xml_version="$(awk '$2 == "LIBXML_DOTTED_VERSION" { gsub(/"/, "", $3); print $3 }' \
      "$sdk/usr/include/libxml2/libxml/xmlversion.h")"
    test -n "$xml_version"
    printf '%s\n' 'Name: libXML' "Version: $xml_version" 'Description: macOS SDK' 'Libs: -lxml2' > libxml-2.0.pc
    if [[ "$(uname -m)" == x86_64 ]]; then flags+=(--disable-x86asm); fi
    flags+=(--enable-securetransport --prefix="$PWD/stage" --install-name-dir=@loader_path
      "--extra-cflags=-I$lame/include -I$sdk/usr/include/libxml2" "--extra-ldflags=-L$lame/lib")
    ;;
  MINGW*|MSYS*)
    export PATH="$PWD/pack/usr/bin:$PWD/pack/ucrt64/bin:$PWD/llvm-mingw-20261202-ucrt-x86_64/bin:/usr/bin"
    deps=../pack/ucrt64
    flags+=(--enable-schannel --disable-x86asm --target-os=mingw32 --arch=x86_64
      --cc=clang --cxx=clang++ --ar=llvm-ar --nm=llvm-nm --ranlib=llvm-ranlib
      --strip=llvm-strip --windres=llvm-windres "--extra-cflags=-I$deps/include" "--extra-ldflags=-L$deps/lib")
    ;;
  *) exit 1 ;;
esac
mkdir -p build
cd build
../ffmpeg-8.1.4/configure "${flags[@]}"
make -j"${COURSE_NAVIGATOR_BUILD_JOBS:-10}"

if [[ "$(uname -s)" == Darwin ]]; then
  make install
  mkdir -p dist
  cp ../stage/bin/ffmpeg ../stage/bin/ffprobe dist/
  for lib in ../stage/lib/*.[0-9]*.dylib; do
    if [[ "${lib##*/}" =~ ^[a-z0-9]+\.[0-9]+\.dylib$ ]]; then cp -L "$lib" dist/; fi
  done
  codec=(dist/libavcodec.*.dylib)
  old="$(otool -L "${codec[0]}" | awk '/libmp3lame.*dylib/ {print $1}')"
  test -n "$old"
  cp -L "$lame/lib/libmp3lame.dylib" dist/libmp3lame.dylib
  chmod u+w dist/*
  install_name_tool -id @loader_path/libmp3lame.dylib dist/libmp3lame.dylib
  install_name_tool -change "$old" @loader_path/libmp3lame.dylib "${codec[0]}"
  # Homebrew LAME 4 can link to mpg123, unlike earlier self-contained bottles.
  mpg="$(otool -L dist/libmp3lame.dylib | awk '/libmpg123.*dylib/ {print $1}')"
  if [[ -n "$mpg" ]]; then
    cp -L "$(brew --prefix mpg123)/lib/libmpg123.dylib" dist/libmpg123.dylib
    chmod u+w dist/libmpg123.dylib
    install_name_tool -id @loader_path/libmpg123.dylib dist/libmpg123.dylib
    install_name_tool -change "$mpg" @loader_path/libmpg123.dylib dist/libmp3lame.dylib
  fi
  for file in dist/*; do
    if otool -L "$file" | awk 'NR > 1 {print $1}' | grep -Ev '^(/System/|/usr/lib/|@loader_path/)'; then
      echo "Unbundled dependency in $file" >&2
      exit 1
    fi
    codesign --force --sign - "$file"
  done
else
  mkdir -p dist
  cp ffmpeg.exe ffprobe.exe lib*/*-[0-9]*.dll dist/
  cp ../pack/ucrt64/bin/{libmp3lame-0,libxml2-16,libiconv-2,libz-1,zlib1}.dll dist/
  llvm-strip --strip-unneeded dist/av*.dll dist/swresample*.dll
fi
