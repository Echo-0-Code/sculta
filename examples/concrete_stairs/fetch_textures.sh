#!/bin/sh
# Download the photo textures and the sky for shot.json into textures/ beside this file.
# All are CC0 (public domain): ambientcg.com and polyhaven.com.
set -eu
cd "$(dirname "$0")"
mkdir -p textures
cd textures
# 2K only where a texel of the 1K images would be larger than half a pixel of the picture.
for file in Concrete006_2K Concrete033_2K Concrete042A_2K Concrete025_1K Concrete028_1K Concrete030_1K Concrete031_1K \
  Concrete037_1K Metal016_1K Metal024_1K; do
  set="${file%_*}"
  [ -f "$set/$file-JPG_Displacement.jpg" ] && continue
  echo "$file"
  curl -fsSL -o "$set.zip" "https://ambientcg.com/get?file=$file-JPG.zip"
  mkdir -p "$set"
  unzip -qo -j "$set.zip" '*.jpg' -x '*_NormalDX.jpg' -d "$set"
  rm "$set.zip"
done
wall=concrete_wall_006
mkdir -p "$wall"
for map in diff rough nor_gl ao disp; do
  [ -f "$wall/${wall}_${map}_2k.jpg" ] || curl -fsSL -o "$wall/${wall}_${map}_2k.jpg" "https://dl.polyhaven.org/file/ph-assets/Textures/jpg/2k/$wall/${wall}_${map}_2k.jpg"
done
sky=kloofendal_43d_clear_puresky
[ -f "$sky.hdr" ] || { echo "$sky"; curl -fsSL -o "$sky.hdr" "https://dl.polyhaven.org/file/ph-assets/HDRIs/hdr/2k/${sky}_2k.hdr"; }
