#!/bin/sh
# Run each parser on minutes.pdf in its own container, with no network and one CPU core.
# Each parser runs once to warm up and once timed.
# Outputs go to out/ and times go to seconds.txt.
cd "$(dirname "$0")"
mkdir -p out
: > seconds.txt
while read -r name packages; do
  docker build -q -t "minutes-$name" --build-arg NAME="$name" --build-arg PACKAGES="$packages" . > /dev/null
  for log in /dev/null seconds.txt; do
    docker run --rm --network none --cpuset-cpus 0 --user "$(id -u):$(id -g)" -v "$PWD/out:/out" "minutes-$name" \
      python -I /opt/parse.py "$name" /opt/minutes.pdf /out >> "$log"
  done
done <<PARSERS
digpdf digpdf==0.2.0
pypdfium2 pypdfium2==5.15.2
markitdown markitdown[pdf]==0.1.9
pymupdf4llm pymupdf4llm==1.28.2
liteparse liteparse==2.15.1
marker marker-pdf==2.2.0
mineru mineru==4.2.3
docling docling==2.132.0 easyocr==1.7.2
xberg xberg==1.3.9
opendataloader opendataloader-pdf==2.7.0
PARSERS
