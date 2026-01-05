# generate-thumbnail

Generate a single PNG thumbnail for a given input file. The output is always PNG (even if the output path has a different extension). If the file type is unsupported or required tools are missing, the utility still produces a generic PNG thumbnail.

## Install dependencies (Ubuntu)

```bash
sudo apt install libvips-tools imagemagick ffmpeg poppler-utils mupdf-tools ghostscript librsvg2-bin libreoffice pandoc pango-utils libarchive-tools p7zip-full sqlite3 openssl file
```

## Usage

```bash
generate-thumbnail <input_path> <output_path> [--size <px>] [--timeout <sec>] [--page <n>] [--verbose]
```

Examples:

```bash
# Basic usage
generate-thumbnail input.pdf /tmp/thumb.png

# Larger size and page selection
generate-thumbnail deck.pptx /tmp/slide.png --size 512 --page 2

# Verbose command logging
generate-thumbnail photo.jpg /tmp/photo.png --verbose
```

## Supported types (summary)

- Raster images: jpg, png, gif, webp, tiff, avif, heic, and more
- SVG: svg, svgz
- PDF
- Video: mp4, mkv, mov, webm, and more
- Audio: mp3, m4a, flac, ogg, wav, and more (cover art or waveform)
- Office docs via LibreOffice: docx/xlsx/pptx, odt/ods/odp, rtf, etc
- Markup/text/code: md, txt, json, xml, yaml, rs, py, js, and more
- Archives: zip, tar.*, 7z, rar, iso, gz, xz, zst, and more
- SQLite databases: sqlite, sqlite3, db
- Certificates: pem/crt/cer/p12/pfx

If a handler or tool is unavailable, a generic PNG thumbnail is generated instead of failing.
