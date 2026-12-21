"""The GitHub Page: README.md as GitHub shows it, with the workspace in place of its WORKSPACE block, and README.md
itself as llms.txt.

    python3 .github/pages/build.py WASM_DIR OUT_DIR

WASM_DIR holds a release's WebAssembly package (digpdf.mjs, digpdf.wasm, pdfium.js, pdfium.wasm and its licence
texts); OUT_DIR gets index.html, llms.txt, logo.svg (the favicon), og-image.png (the link preview) and wasm/. The
Markdown is made HTML by GitHub's own API, as it shows a README.md (POST /markdown, mode markdown), with GITHUB_TOKEN
where it is set."""
import json, os, pathlib, shutil, sys, urllib.request

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[1]
START, END = "<!-- WORKSPACE_START -->", "<!-- WORKSPACE_END -->"
WASM = ("digpdf.mjs", "digpdf.wasm", "pdfium.js", "pdfium.wasm")
# the texts a package carries, as many as it has: LICENSE up to 0.5.0, LICENSE-MIT and LICENSE-APACHE since 0.5.1
TEXTS = ("LICENSE", "LICENSE-MIT", "LICENSE-APACHE", "THIRD-PARTY-NOTICES.txt")


def html_of(md):
    headers = {"Accept": "application/vnd.github+json", "User-Agent": "digpdf-pages", "X-GitHub-Api-Version": "2022-11-28"}
    if os.environ.get("GITHUB_TOKEN"):
        headers["Authorization"] = "Bearer " + os.environ["GITHUB_TOKEN"]
    body = json.dumps({"text": md, "mode": "markdown"}).encode("utf-8")
    with urllib.request.urlopen(urllib.request.Request("https://api.github.com/markdown", data=body, headers=headers), timeout=60) as r:
        return r.read().decode("utf-8")


def main():
    wasm, out = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    assert readme.count(START) == 1 and readme.count(END) == 1, "README.md has one WORKSPACE block"
    top, rest = readme.split(START)
    bottom = rest.split(END)[1]
    page = (HERE / "page.html").read_text(encoding="utf-8")
    assert page.count("<!-- TOP -->") == 1 and page.count("<!-- BOTTOM -->") == 1
    page = page.replace("<!-- TOP -->", html_of(top)).replace("<!-- BOTTOM -->", html_of(bottom))
    # a heading's anchor is named as its link names it (GitHub's own pages add the prefix and take it off by script)
    page = page.replace(' id="user-content-', ' id="')
    if out.exists():
        shutil.rmtree(out)
    (out / "wasm").mkdir(parents=True)
    (out / "index.html").write_text(page, encoding="utf-8")
    shutil.copyfile(ROOT / "README.md", out / "llms.txt")
    shutil.copyfile(ROOT / "logo.svg", out / "logo.svg")
    shutil.copyfile(HERE / "og-image.png", out / "og-image.png")
    for name in WASM:
        shutil.copyfile(wasm / name, out / "wasm" / name)
    for name in TEXTS:
        if (wasm / name).is_file():
            shutil.copyfile(wasm / name, out / "wasm" / name)


if __name__ == "__main__":
    main()
