# Minutes test

This test evaluates ten PDF parsers on [minutes.pdf](minutes.pdf) ([page.png](page.png)), a single born-digital A4 page created for the test. The page contains a two-column details block, a table with merged header cells and footnote marks, superscript footnote numbers, a boxed note, and three text columns.

## Method

Each parser ran on one CPU core with default settings. Measured times include imports and model loading.

For each parser, Claude Opus 5.5 received only that parser's output and answered nine questions five times each, producing 45 answers per parser. It was instructed to reply "cannot be determined" if the output did not answer the question. Claude Sonnet 5.5 judged each reply against the expected answer. Every question has a definite answer on the page, so "cannot be determined" and replies that hedged between answers counted as wrong. All questions, expected answers, replies, and verdicts are in [results.json](results.json).

## Results

| Parser | Call | Correct (of 45) | Time (s) | Output |
| --- | --- | ---: | ---: | --- |
| **digpdf 0.2.0** | `digpdf.html(pdf)` | **45** | 0.11 | [out/digpdf.html](out/digpdf.html) |
| pypdfium2 5.15.2 | `PdfDocument(pdf)[0].get_textpage().get_text_range()` | 30 | 0.09 | [out/pypdfium2.txt](out/pypdfium2.txt) |
| MarkItDown 0.1.9 | `MarkItDown().convert(pdf)` | 30 | 0.67 | [out/markitdown.md](out/markitdown.md) |
| PyMuPDF4LLM 1.28.2 | `to_markdown(pdf, page_chunks=True)` | 25 | 1.71 | [out/pymupdf4llm.md](out/pymupdf4llm.md) |
| LiteParse 2.15.1 | `LiteParse(output_format="markdown").parse(pdf)` | 20 | 0.09 | [out/liteparse.md](out/liteparse.md) |
| Marker 2.2.0 | `PdfConverter(artifact_dict=create_model_dict())(pdf)` | 20 | 10.31 | [out/marker.md](out/marker.md) |
| MinerU 4.2.3 | `mineru-kit parse pdf -o out` | 20 | 17.65 | [out/mineru.md](out/mineru.md) |
| Docling 2.132.0 | `DocumentConverter().convert(pdf)` | 20 | 43.83 | [out/docling.md](out/docling.md) |
| Xberg 1.3.9 | `extract(..., ExtractionConfig(output_format="markdown"))` | 18 | 0.34 | [out/xberg.md](out/xberg.md) |
| OpenDataLoader 2.7.0 | `convert(pdf, format="markdown", to_stdout=True)` | 15 | 1.01 | [out/opendataloader.md](out/opendataloader.md) |

## Questions

| # | Question | Expected answer |
| ---: | --- | --- |
| 1 | How many people attended the meeting? | 4 |
| 2 | Who attended? | Hannah Clark, Claire Lloyd Thomas, Grant Lewis Davies and Martin Hughes |
| 3 | Who took the minutes? | Hannah |
| 4 | What time was the meeting held? | 1 to 2:30 pm |
| 5 | Which room is shown as the venue? | Committee Room 3 |
| 6 | When does surfacing on Bramley Road start? | 9 March |
| 7 | How many schools does the school signage scheme cover? | 14 |
| 8 | In the 'Safer Routes to School, phase 2' row of Table 1, what is the earliest financial year with a funding amount shown? | 2027/28 |
| 9 | What website was this example document made for? | digpdf.com |
