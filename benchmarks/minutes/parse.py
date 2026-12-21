"""Run one parser on one PDF with its default settings.
Writes the output to OUT and prints how many seconds it took, including importing the parser.

    python -I parse.py NAME PDF OUT
"""
import sys
import time


def digpdf(pdf):
    import digpdf
    return digpdf.html(pdf)


def pypdfium2(pdf):
    import pypdfium2
    return pypdfium2.PdfDocument(pdf)[0].get_textpage().get_text_range().replace("\r\n", "\n")


def markitdown(pdf):
    from markitdown import MarkItDown
    return MarkItDown().convert(pdf).text_content


def pymupdf4llm(pdf):
    import pymupdf4llm
    return pymupdf4llm.to_markdown(pdf, page_chunks=True)[0]["text"].strip("\n") + "\n"


def liteparse(pdf):
    from liteparse import LiteParse
    return (LiteParse(output_format="markdown").parse(pdf).pages[0].markdown or "").strip("\n") + "\n"


def marker(pdf):
    from marker.converters.pdf import PdfConverter
    from marker.models import create_model_dict
    from marker.output import text_from_rendered
    return text_from_rendered(PdfConverter(artifact_dict=create_model_dict())(pdf))[0]


def mineru(pdf):
    import glob, os, subprocess, tempfile
    out = tempfile.mkdtemp()
    subprocess.run(["mineru-kit", "parse", pdf, "-o", out], check=True, capture_output=True)
    return open(glob.glob(os.path.join(out, "**", "*.md"), recursive=True)[0], encoding="utf-8").read()


def docling(pdf):
    from docling.document_converter import DocumentConverter
    doc = DocumentConverter().convert(pdf, raises_on_error=False).document
    return doc.export_to_markdown(page_no=1).strip("\n") + "\n"


def xberg(pdf):
    import asyncio
    from xberg import ExtractInput, ExtractionConfig, extract
    return asyncio.run(extract(ExtractInput(kind="uri", uri=pdf), ExtractionConfig(output_format="markdown"))).results[0].content


def opendataloader(pdf):
    import opendataloader_pdf
    return opendataloader_pdf.convert(pdf, format="markdown", to_stdout=True, quiet=True)


EXT = {"digpdf": "html", "pypdfium2": "txt"}

if __name__ == "__main__":
    name, pdf, out = sys.argv[1:4]
    start = time.perf_counter()
    text = globals()[name](pdf)
    seconds = time.perf_counter() - start
    with open(f"{out}/{name}.{EXT.get(name, 'md')}", "w", encoding="utf-8") as f:
        f.write(text)
    print(name, "%.2f" % seconds)
