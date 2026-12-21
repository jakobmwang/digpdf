# ParseBench 2 benchmark

This benchmark uses LlamaIndex's [ParseBench 2](https://www.parsebench.ai/) (`parse-bench` 2.1.2, dataset `ParseBench-2`), which contains 4,317 cases (pages). All setups were scored with ParseBench's rule-based evaluation. The overall score is the mean of six dimensions (text, formatting, tables, charts, layout, and forms), shown from 0 to 100.

## Setups

1. **LiteParse 2.24.0.** ParseBench's own LiteParse pipeline, Markdown output, and OCR off.
2. **digpdf 0.5.0 (text layer only).** `digpdf` HTML converted to ParseBench's layout format by a small adapter.
3. **Qwen3.8 27B (vision only).** `Qwen/Qwen3.8-27B-FP8` on vLLM, given every page image with ParseBench's own layout prompt. Reasoning effort was set to medium, with limits of 16,384 output tokens and 600 s per page.
4. **digpdf 0.5.0 gate + Qwen3.8 27B.** Pages where `digpdf`'s output contains `data-visual` or `<img>` go to Qwen without a draft (same prompt as setup 3), which is 2,331 of 4,317 cases (54%). The other 46% of pages use `digpdf`'s output alone with no VLM call.
5. **digpdf 0.5.0 gate & draft + Qwen3.8 27B.** Same 54% gate as setup 4, except Qwen receives the page image, ParseBench's prompt plus one paragraph asking it to correct the draft, and `digpdf`'s output in ParseBench's layout format as the draft. Its output token limit is 16,384 plus the length of the draft and the added paragraph. The other 46% of pages use `digpdf`'s output alone with no VLM call.
6. **digpdf 0.5.0 draft + Qwen3.8 27B (all pages).** Same as setup 5, except every page goes to Qwen with the draft.

## Results

| Setup | VLM calls | Overall | Text | Formatting | Tables | Charts | Layout | Forms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| LiteParse 2.24.0 | 0% | 53.1 | 52.7 | 69.0 | 63.1 | 3.5 | 60.1 | 70.4 |
| digpdf 0.5.0 (text layer only) | 0% | 57.0 | 58.9 | 73.4 | 62.9 | 2.3 | 73.7 | 70.6 |
| Qwen3.8 27B (vision only) | 100% | 75.3 | 82.6 | 79.5 | 79.0 | 68.3 | 66.3 | 76.2 |
| digpdf 0.5.0 gate + Qwen3.8 27B | 54% | 75.4 | 82.7 | 87.2 | 75.1 | 64.6 | 69.5 | 73.3 |
| digpdf 0.5.0 gate & draft + Qwen3.8 27B | 54% | 80.3 | 86.2 | **90.7** | 76.7 | 67.8 | 83.6 | 76.5 |
| **digpdf 0.5.0 draft + Qwen3.8 27B (all pages)** | 100% | **83.8** | **87.6** | 90.4 | **87.6** | **71.9** | **84.9** | **80.6** |
