"""Register five ParseBench pipelines (liteparse, digpdf, qwen, digpdf_gate_qwen and digpdf_draft_qwen).

    python pipelines.py run PIPELINE --dataset parsebench-2 --input_dir DATA --output_dir OUT

Requires parse-bench 2.1.2 and digpdf 0.5.0. The Qwen pipelines use the vLLM server at QWEN35_SERVER_URL with
VLLM_API_KEY. The liteparse pipeline uses the `lit` CLI from LiteParse 2.24.0.
"""
import copy
import re
import sys
from datetime import datetime
from pathlib import Path

import aiohttp
import digpdf

import adapter
from parse_bench.evaluation.layout_adapters.adapters import LiteParseLayoutAdapter, QwenLayoutAdapter
from parse_bench.extensions import register_layout_adapter, register_pipeline, register_provider
from parse_bench.inference.providers.base import Provider, ProviderPermanentError
from parse_bench.inference.providers.parse.qwen import PROMPT_LAYOUT, QwenProvider
from parse_bench.schemas.parse_output import LayoutItemIR, LayoutSegmentIR, PageIR, ParseLayoutPageIR, ParseOutput
from parse_bench.schemas.pipeline import PipelineSpec
from parse_bench.schemas.pipeline_io import InferenceResult, RawInferenceResult
from parse_bench.schemas.product import ProductType

# Appended to ParseBench's prompt when sending a digpdf draft to Qwen.
PARAGRAPH = (
    "\nBelow is a draft of this page in the same JSON format, read by a PDF parser from the file's text layer. "
    "Correct it against the image and return the complete corrected JSON array.\n"
    "- Words: the draft's words come from the file and are usually exact; keep them where the image shows the same "
    "text. Where the draft has unreadable characters (such as �) or text that differs from the image, take the "
    "text from the image. Add text the image shows that the draft lacks.\n"
    "- Structure: the draft's elements, categories, reading order and table structure are the parser's guess and "
    "can be wrong. Take them from the image: a chart whose labels and numbers the draft gives as separate elements "
    "is one Picture with its data as an HTML table, as rule 3 asks; text the image shows as a table is one Table; "
    "a table's header rows, spans and empty cells follow the image.\n"
    "- Figures: a Picture in the draft only gives where a figure, a formula or another area stands that the parser "
    "could not read as text. Read the area from the image and follow rules 2 and 3. A chart or graph is a Picture "
    "with every data point in an HTML table with flat combined column headers; estimate each value from the drawing "
    "where no number is printed, and leave no data cell empty. A formula is a Formula, text is Text or another text "
    "category, a table is a Table, and any other picture is a Picture without text.\n"
    "- Underline and strikeout: keep the draft's <u> and <s> tags on exactly the words they mark, unless the image "
    "shows otherwise. Markdown has no underline, so underlined text stays in <u></u>.\n"
    "- Checkboxes: write every checkbox and radio button the image shows, ☒ when it is marked and ☐ when it is "
    "empty, also where the draft has no box for it.\n"
    "- Leave out dot leaders (rows of dots between a label and its value or page number).\n\nDraft:\n{draft}\n"
)
GATE = re.compile(r"\bdata-visual\b|<img data-bbox=")  # Pages the gate sends to Qwen.


def html_of(path):
    try:
        return digpdf.html(path)
    except digpdf.Unreadable as e:
        raise ProviderPermanentError(f"digpdf: {e}") from e


@register_provider("digpdf")
class DigpdfProvider(Provider):
    def run_inference(self, pipeline, request):
        started = datetime.now()
        text = html_of(request.source_file_path)
        done = datetime.now()
        return RawInferenceResult(request=request, pipeline=pipeline, pipeline_name=pipeline.pipeline_name,
                                  product_type=request.product_type, raw_output={"html": text}, started_at=started,
                                  completed_at=done, latency_in_ms=int((done - started).total_seconds() * 1000))

    def normalize(self, raw):
        pages, layout = [], []
        for n, md, items in adapter.read(raw.raw_output["html"]):
            pages.append(PageIR(page_index=n - 1, markdown=md))
            its = []
            for label, (x0, y0, x1, y1), text, table in items:
                seg = LayoutSegmentIR(x=x0 / 1000, y=y0 / 1000, w=(x1 - x0) / 1000, h=(y1 - y0) / 1000, confidence=1.0, label=label)
                its.append(LayoutItemIR(type=label, value=text, md=text, html=table, bbox=seg, layout_segments=[seg]))
            if its:
                layout.append(ParseLayoutPageIR(page_number=n, width=1000.0, height=1000.0, md=md, items=its))
        output = ParseOutput(task_type="parse", example_id=raw.request.example_id, pipeline_name=raw.pipeline_name,
                             pages=pages, layout_pages=layout, markdown="\n\n".join(p.markdown for p in pages))
        return InferenceResult(request=raw.request, pipeline_name=raw.pipeline_name, product_type=raw.product_type,
                               raw_output=raw.raw_output, output=output, started_at=raw.started_at,
                               completed_at=raw.completed_at, latency_in_ms=raw.latency_in_ms)


@register_layout_adapter("digpdf", priority=90)
class DigpdfLayoutAdapter(LiteParseLayoutAdapter):
    @classmethod
    def matches(cls, inference_result):
        return isinstance(inference_result.output, ParseOutput) and "html" in (inference_result.raw_output or {})


@register_provider("qwen3_8_draft")
class DraftProvider(QwenProvider):
    """Qwen provider that appends digpdf's page draft to the prompt.
    When gate is enabled, only pages with data-visual or <img> are sent to Qwen. Other pages use the draft directly."""

    def run_inference(self, pipeline, request):
        me = copy.copy(self)
        path = Path(request.source_file_path)
        text = html_of(path) if path.suffix.lower() == ".pdf" else None
        me.drafts = None if text is None else adapter.drafts(text)
        me.ask = text is None or not self.base_config.get("gate") or bool(GATE.search(text))
        return QwenProvider.run_inference(me, pipeline, request)

    async def _run_inference_pages_async(self, pages):
        out = []
        for i, (image, width, height) in enumerate(pages):
            draft = None if self.drafts is None else self.drafts.get(i, [])
            if not self.ask:
                out.append({"page_index": i, "width": width, "height": height, "raw_response": adapter.as_json(draft),
                            "layout_items": draft})
                continue
            me = copy.copy(self)
            if draft is not None:
                # Drop text from Picture items so Qwen reads figures from the image.
                shown = [{k: v for k, v in it.items() if not (k == "text" and it["category"] == "Picture")} for it in draft]
                extra = PARAGRAPH.format(draft=adapter.as_json(shown))
                me._prompt = PROMPT_LAYOUT + extra
                # Add the draft token count to max_tokens and scale the timeout proportionally.
                me._max_tokens = self._max_tokens + await self._tokens(extra)
                me._timeout = self._timeout * me._max_tokens / self._max_tokens
            page = (await QwenProvider._run_inference_async(me, image, width, height))["pages"][0]
            out.append({**page, "page_index": i})
        return {"pages": out, "prompt_mode": "layout",
                "_config": {"server_url": self._server_url, "model": self._model, "dpi": self._dpi}}

    async def _tokens(self, text):
        """Count how many tokens text adds to a prompt on this server."""
        async def prompt_tokens(t):
            payload = {"model": self._model, "messages": [{"role": "user", "content": [{"type": "text", "text": t}]}],
                       "max_tokens": 1, "temperature": 0, "chat_template_kwargs": {"enable_thinking": False}}
            headers = {"Authorization": f"Bearer {self._api_key}"} if self._api_key else {}
            async with aiohttp.ClientSession() as session:
                async with session.post(f"{self._server_url.rstrip('/')}/v1/chat/completions", json=payload, headers=headers) as r:
                    return (await r.json())["usage"]["prompt_tokens"]
        return await prompt_tokens(text) - await prompt_tokens("")


@register_layout_adapter("qwen3_8_draft", priority=90)
class DraftLayoutAdapter(QwenLayoutAdapter):
    pass


QWEN = {"model": "Qwen/Qwen3.8-27B-FP8", "prompt_mode": "layout", "enable_thinking": True, "reasoning_effort": "medium"}
for name, provider, config in [
    ("liteparse", "liteparse", {"output_format": "markdown", "ocr_enabled": False}),
    ("digpdf", "digpdf", {}),
    ("qwen", "qwen3_8", QWEN),
    ("digpdf_gate_qwen", "qwen3_8_draft", {**QWEN, "gate": True}),
    ("digpdf_draft_qwen", "qwen3_8_draft", QWEN),
]:
    register_pipeline(PipelineSpec(pipeline_name=name, provider_name=provider, product_type=ProductType.PARSE,
                                   config=config, per_file_timeout=7200 if "qwen" in name else None))

if __name__ == "__main__":
    from parse_bench.cli import main
    sys.exit(main())
