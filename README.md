<p align="center"><a href="https://digpdf.com/"><img src="https://raw.githubusercontent.com/jakobmwang/digpdf/main/logo.svg" alt="digpdf" width="280"></a></p>

# digpdf

**PDF to HTML for AI agents and ingestion pipelines**

[![PyPI](https://img.shields.io/pypi/v/digpdf)](https://pypi.org/project/digpdf/)
[![npm](https://img.shields.io/npm/v/digpdf)](https://www.npmjs.com/package/digpdf)

`digpdf` is a text-layer parser designed to empower and offload your vision model for document understanding. It supplies your agent or pipeline with rich document structure and signals when vision is necessary, effectively improving both accuracy and resource usage:

- Converts born-digital PDFs directly to HTML, with reading order, tables, and styles intact
- Flags pages with scans, charts, formulas, or images and renders them to PNG
- Neuters hidden content to protect against prompt injections
- Lightweight, runs on any platform with no GPU and zero dependencies
- **100% free, commercial use included (MIT or Apache 2.0)**

## Try it first

`digpdf` is so lightweight, it runs right in your browser. No sign-up needed. No installs needed. Your files never leave your device.

<!-- WORKSPACE_START -->
Try it first at [digpdf.com](https://digpdf.com/).
<!-- WORKSPACE_END -->

## Why a new text-layer parser?

Easiest to show. It takes just a single born-digital A4 page containing everyday layout elements to cause unrecoverable information loss using common PDF parsers. Asking a frontier model factual questions about the document produces no answer, or even a confidently *wrong* answer.

| 9 questions asked to Claude Opus 5.5| minutes.pdf |
| - | - |
| 1. *How many people attended the meeting?*<br>2. *Who attended?*<br>3. *Who took the minutes?*<br>4. *What time was the meeting held?*<br>5. *Which room is shown as the venue?*<br>6. *When does surfacing on Bramley Road start?*<br>7. *How many schools does the school signage scheme cover?*<br>8. *In the 'Safer Routes to School, phase 2' row of Table 1, what is the earliest financial year with a funding amount shown?*<br>9. *What website was this example document made for?* | [<img src="https://raw.githubusercontent.com/jakobmwang/digpdf/main/benchmarks/minutes/page.png" alt="Single A4 page" width="175">](https://github.com/jakobmwang/digpdf/blob/main/benchmarks/minutes/minutes.pdf) |

We asked each question five times for each parser output. Here are the results:

| Parser | Score | Count | Names | Taker | Time | Room | Surf. | Schools | Year | Site | Sec |
| --- | ---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | ---: |
| **digpdf 0.2.0** | **45/45** | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | **0.11** |
| pypdfium2 5.15.2 | 30/45 | ✅ | ✅ | ✅ | ✅ | ❌ | ✅ | ❌ | ❌ | ✅ | 0.09 |
| MarkItDown 0.1.9 | 30/45 | ✅ | ✅ | ✅ | ✅ | ❌ | ❌ | ❌ | ✅ | ✅ | 0.67 |
| PyMuPDF4LLM 1.28.2 | 25/45 | ❌ | ❌ | ✅ | ✅ | ❌ | ✅ | ✅ | ❌ | ✅ | 1.71 |
| LiteParse 2.15.1 | 20/45 | ❌ | ❌ | ✅ | ✅ | ❌ | ✅ | ❌ | ❌ | ✅ | 0.09 |
| Marker 2.2.0 | 20/45 | ❌ | ❌ | ✅ | ✅ | ❌ | ✅ | ❌ | ✅ | ❌ | 10.31 |
| MinerU 4.2.3 | 20/45 | ❌ | ❌ | ✅ | ✅ | ❌ | ✅ | ✅ | ❌ | ❌ | 17.65 |
| Docling 2.132.0 | 20/45 | ❌ | ❌ | ❌ | ✅ | ❌ | ✅ | ✅ | ✅ | ❌ | 43.83 |
| Xberg 1.3.9 | 18/45 | ❌ | ❌ | ✅ | ✅ | ❌ | ⚠️ | ❌ | ✅ | ❌ | 0.34 |

✅ 5/5 correct · ⚠️ 3/5 · ❌ 0/5 · Times are single-core (incl. imports and model loading).

[Full test details here](https://github.com/jakobmwang/digpdf/tree/main/benchmarks/minutes).

## Better accuracy with fewer resources

The best part about `digpdf` is that it acts both as a *draft* and a *gate* for vision models, improving accuracy *and* resource usage at the same time.

We evaluated this across thousands of real documents, running it on LlamaIndex's [ParseBench 2](https://www.parsebench.ai/) (4,317 cases, scored 0 to 100). Document benchmarks are hard to get right and inevitably narrow, but ParseBench 2 is one of the strongest public evaluations available.

As a vision gate, we used the presence of `data-visual` or `<img>` in `digpdf`'s output for each page. As a vision draft, we simply passed along its output.

Here are the results:

| Setup | VLM calls | ParseBench 2 | Notes |
| --- | ---: | ---: | --- |
| LiteParse 2.24.0 | 0% | 53.1 | Text layer baseline |
| **digpdf 0.5.0** (text layer only) | 0% | **57.0** | **Beats LiteParse** on its own benchmark |
| Qwen3.8 27B (vision only) | 100% | 75.3 | VLM baseline |
| **digpdf 0.5.0** gate + Qwen3.8 27B | **54%** | **75.4** | Same score, **46% fewer VLM calls** |
| **digpdf 0.5.0** gate & draft + Qwen3.8 27B | **54%** | **80.3** | **+4.9 points, 46% fewer VLM calls** |
| **digpdf 0.5.0** draft + Qwen3.8 27B (all pages) | 100% | **83.8** | **+8.5 points** over VLM baseline |

Conclusion:

- Without a VLM, `digpdf` beats LlamaIndex's LiteParse on its own benchmark (**57.0** vs **53.1**).
- Using `digpdf` as a gate alone matches running Qwen3.8 27B on every page (**75.4** vs **75.3**) while cutting VLM calls by **46%**.
- Adding `digpdf` output as a draft on those same flagged pages (**54%** of cases) beats the VLM baseline (**80.3** vs **75.3**, **+4.9 points**).
- Passing `digpdf` output as a draft on every page lifts Qwen3.8 27B to **83.8** (**+8.5 points**).

[Full benchmark details here](https://github.com/jakobmwang/digpdf/tree/main/benchmarks/parsebench2).

## Quick start

Python ships a prebuilt binary bundling PDFium. npm runs `digpdf` and PDFium in WebAssembly.

### Command line

```bash
uvx digpdf report.pdf > report.html
npx digpdf report.pdf > report.html
```

```bash
# Install with uv tool install digpdf, pip install digpdf or npm install -g digpdf
digpdf report.pdf > report.html
digpdf report.pdf 3 > page-3.png
digpdf report.pdf 3 404,262,593,292 > block.png     # render a data-bbox area
digpdf report.pdf 4ab275a3… > image.jpg             # extract an image by data-sha256
```

### Python

```python
# uv add digpdf / pip install digpdf
import digpdf

html = digpdf.html("report.pdf")
page = digpdf.image("report.pdf", 3)                # PNG bytes
block = digpdf.image("report.pdf", 3, "404,262,593,292")
picture = digpdf.image("report.pdf", "4ab275a3…")   # JPEG or PNG bytes by data-sha256
```

### JavaScript (Node.js & browser)

```js
// npm install digpdf
import { readFile } from "node:fs/promises";
import { load } from "digpdf";

const pdf = await readFile("report.pdf");
const digpdf = await load();

const { html, notes } = await digpdf.html(pdf, "report.pdf");
const page = await digpdf.image(pdf, 3);            // PNG Uint8Array
const block = await digpdf.image(pdf, 3, "404,262,593,292");
const picture = await digpdf.image(pdf, "4ab275a3…");
```

Pass a `Uint8Array`, `ArrayBuffer`, or Node.js `Buffer`. Conversion and rendering block the calling thread. In browsers, run `digpdf` in a module Web Worker and allow `'unsafe-eval'` in CSP.

- Python package runs on Linux, macOS, and Windows (x86-64 and ARM64), Python 3.8+
- npm package runs on Node.js 20+ and in browsers

### Build from source

```bash
python3 rust/tools/dist.py pdfium
cargo build --release --manifest-path rust/Cargo.toml
```

## Output format

### Attributes

| Attribute | Meaning |
| --- | --- |
| `data-page` | 1-based page number on each page `<div>`. |
| `data-bbox` | `left,top,right,bottom` on a 0–1000 grid. Pass to `digpdf` to render to PNG. |
| `class="s3"` | Primary block style, defined as CSS in `<head>`. |
| `data-visual` | Scan, chart, formula, or visual block that needs a vision model. Render to PNG. |
| `data-sha256` | SHA-256 of an embedded `<img>`. Pass to `digpdf` to extract the image file. |
| `data-hidden` | How content is hidden (`offpage`, `clipped`, `covered`, `invisible`, `samecolour`, `tiny`). |
| `data-text` | Hidden text moved out of the visible flow (covered text, embedded OCR layer). |
| `data-ocr` | Wraps a scanned page's embedded OCR text. Its value is the scan's bounding box. |
| `data-field` | Form field value. Checkboxes and radio buttons render as ☒ or ☐. |

### Elements

| Element | Meaning |
| --- | --- |
| `<h1>`–`<h6>` | Guessed heading, ranked by style size. |
| `<header>`, `<footer>` | Running headers and footers. |
| `<p>` | Text-only block. Other blocks use `<div>`. |
| `<th>` | Cell in a guessed table header row. |

### Hidden text

`digpdf` moves hidden text out of the visible flow into `data-text` on `[data-hidden]` elements. Strip `data-text` as well if you want it completely removed before sending HTML to a model.

```python
# uv add digpdf beautifulsoup4
import digpdf
from bs4 import BeautifulSoup

soup = BeautifulSoup(digpdf.html("report.pdf"), "html.parser")
for el in soup.select("[data-hidden]"):
    el.attrs.pop("data-text", None)  # keeps data-hidden and data-bbox
html_for_the_model = str(soup)
```

### Traceability

`<head>` records `<meta name="generator">` (digpdf version) and `<meta name="source.sha256">` (source file hash). Same file + same version = byte-identical HTML.

## FAQ

### Why HTML?

Less loss. Still structured. Use it directly like Markdown, or prune what you don't need just as easily as JSON. HTML keeps merged and empty table cells, superscripts (`14` with footnote `3`, not `143`), font styles, coordinates, visual flags, and hidden text without inventing a custom schema.

### Doesn't HTML use more tokens than Markdown?

A bit more markup, though `digpdf` keeps tags minimal and moves repeated styles into `<head>`. The extra tokens are small compared to a model answering wrong because a table or column broke, and you can strip any tags or attributes you do not need.

### Does it do OCR?

No. `digpdf` reads the text layer only. Scans, charts, formulas, and visual blocks are flagged with `data-visual` (or `<img>`) so you can render them to PNG for a vision model.

### Why not just send every page to a vision model?

You can, and `digpdf` still helps. Passing `digpdf` output as a draft alongside the page image lifted Qwen3.8 27B from 75.3 to 83.8 on ParseBench 2. Using it as a gate sends only flagged pages (54% of cases) to vision and still beats vision-only on every page (80.3 vs 75.3).

### Does it make any network calls?

No. Everything runs locally on CPU or in WebAssembly in your browser. Your files never leave your machine.

### What about encrypted or damaged PDFs?

Encrypted PDFs fail with a password error. Damaged PDFs that PDFium refuses fail with an error, and files PDFium has to repair emit a warning on stderr instead of passing silently.

## Licence

Dual-licensed under [MIT](https://github.com/jakobmwang/digpdf/blob/main/LICENSE-MIT) or [Apache-2.0](https://github.com/jakobmwang/digpdf/blob/main/LICENSE-APACHE), at your option. See [THIRD-PARTY-NOTICES.txt](https://github.com/jakobmwang/digpdf/blob/main/THIRD-PARTY-NOTICES.txt) for bundled third-party notices.

## Links

- [digpdf.com](https://digpdf.com/) (Try it first)
- [GitHub](https://github.com/jakobmwang/digpdf)
- [GitHub releases](https://github.com/jakobmwang/digpdf/releases)
- [PyPI](https://pypi.org/project/digpdf/)
- [npm](https://www.npmjs.com/package/digpdf)
