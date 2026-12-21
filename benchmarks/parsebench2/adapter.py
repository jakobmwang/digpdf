"""Convert digpdf HTML into the two formats ParseBench expects.
read() produces markdown and layout items. drafts() produces the JSON list for the Qwen layout prompt.
Each section becomes one item with its data-bbox on a 0 to 1000 grid."""
import html
import json
import re
from html.parser import HTMLParser

VOID = {"img", "br", "meta"}
BLOCKS = ("table", "ul", "ol", "pre")
INLINE = ("b", "i", "u", "s", "sup", "sub")
IMAGE = "![]()"
LABELS = {"table": "Table", "list": "List-item", "visual": "Picture", "image": "Picture"}


class Node:
    def __init__(self, tag, attrs, parent):
        self.tag, self.attrs, self.parent, self.kids = tag, attrs, parent, []


class Tree(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.root = self.cur = Node("#root", {}, None)

    def handle_starttag(self, tag, attrs):
        n = Node(tag, dict(attrs), self.cur)
        self.cur.kids.append(n)
        if tag not in VOID:
            self.cur = n

    def handle_startendtag(self, tag, attrs):
        self.cur.kids.append(Node(tag, dict(attrs), self.cur))

    def handle_endtag(self, tag):
        n = self.cur
        while n is not None and n.tag != tag:
            n = n.parent
        if n is not None and tag not in VOID:
            self.cur = n.parent

    def handle_data(self, data):
        self.cur.kids.append(data)


def find(n, tag):
    return next((k for k in n.kids if not isinstance(k, str) and k.tag == tag), None)


def in_visual(n):
    while n.parent is not None:
        n = n.parent
        if "data-visual" in n.attrs:
            return True
    return False


def ocr_text(n):
    """Return the text of a hidden scan OCR layer."""
    return n.attrs.get("data-text", "") if "data-ocr" in n.attrs else ""


def text_of(n, cell=False):
    """Render a node as escaped text, keeping inline formatting tags."""
    if isinstance(n, str):
        return html.escape(n, quote=False)
    if "hidden" in n.attrs:
        return html.escape(ocr_text(n), quote=False)
    if n.tag == "img":
        return "" if cell else IMAGE
    if n.tag == "br":
        return "<br>" if cell else "\n"
    if n.tag in BLOCKS:
        return "\n\n" + block(n) + "\n\n"
    inner = "".join(text_of(k, cell) for k in n.kids)
    if n.tag in INLINE and inner.strip():
        return "<%s>%s</%s>" % (n.tag, inner, n.tag)
    return inner


def block(n):
    if n.tag == "pre":
        return "```\n" + html.escape("".join(k for k in n.kids if isinstance(k, str)), quote=False).strip("\n") + "\n```"
    if n.tag in ("ul", "ol"):
        out, k = [], int(n.attrs.get("start", 1)) - 1
        for li in n.kids:
            if isinstance(li, str):
                continue
            k = int(li.attrs["value"]) if "value" in li.attrs else k + 1
            head = "%d. " % k if n.tag == "ol" else "- "
            lines = text_of(li).strip("\n").split("\n")
            out += [(head if j == 0 else " " * len(head)) + t for j, t in enumerate(lines)]
        return "\n".join(out)
    return table(n)


def table(t):
    """Render an HTML table. Leading rows of <th> cells go in <thead>, and later ones stay as <th> in <tbody>.
    Tables inside a data-visual region put all rows in <tbody> with <td> cells."""
    rows = []

    def walk(n):
        for k in n.kids:
            if isinstance(k, str):
                continue
            if k.tag == "tbody":
                walk(k)
            elif k.tag == "tr":
                rows.append([c for c in k.kids if not isinstance(c, str)])

    walk(t)
    heads = [bool(cells) and all(c.tag == "th" for c in cells) and not in_visual(t) for cells in rows]

    def tr(cells, tag):
        out = []
        for c in cells:
            text = " ".join(text_of(c, True).split()).replace(" <br> ", "<br>")
            cs, rs = int(c.attrs.get("colspan", 1)), int(c.attrs.get("rowspan", 1))
            span = (' colspan="%d"' % cs if cs > 1 else "") + (' rowspan="%d"' % rs if rs > 1 else "")
            out.append("<%s%s>%s</%s>" % (tag, span, text, tag))
        return "<tr>" + "".join(out) + "</tr>"

    n = next(i for i, h in enumerate(heads + [False]) if not h)
    out = ["<table>"]
    if n:
        out += ["<thead>"] + [tr(cells, "th") for cells in rows[:n]] + ["</thead>"]
    if rows[n:]:
        out += ["<tbody>"] + [tr(cells, "th" if h else "td") for cells, h in zip(rows[n:], heads[n:])] + ["</tbody>"]
    return "\n".join(out + ["</table>"])


def plain(n):
    """Extract plain text for a layout item."""
    if isinstance(n, str):
        return n
    if "hidden" in n.attrs:
        return ocr_text(n)
    if n.tag == "img":
        return ""
    if n.tag == "br":
        return " "
    sep = " " if n.tag in ("td", "th", "tr", "li") else ""
    return sep + "".join(plain(k) for k in n.kids) + sep


def sections(page):
    """Yield (node, kind) for each section on a page, where kind is text, table, list, code, visual or image."""
    for s in page.kids:
        if isinstance(s, str):
            continue
        if "data-ocr" in s.attrs and "hidden" not in s.attrs:
            yield from sections(s)
        elif "hidden" in s.attrs:
            if ocr_text(s):
                yield s, "text"
        elif s.tag == "img":
            yield s, "image"
        elif "data-visual" in s.attrs:
            yield s, "visual"
        else:
            inner = [k for k in s.kids if not isinstance(k, str) and k.tag in BLOCKS]
            words = "".join(k for k in s.kids if isinstance(k, str)).strip()
            if len(inner) == 1 and not words:
                yield s, {"table": "table", "pre": "code"}.get(inner[0].tag, "list")
            else:
                yield s, "text"


def markdown_of(s):
    if "hidden" in s.attrs:
        return text_of(s).strip("\n")
    parts = ["\n\n" + block(k) + "\n\n" if not isinstance(k, str) and k.tag in BLOCKS else text_of(k) for k in s.kids]
    return re.sub(r"\n{3,}", "\n\n", "".join(parts)).strip("\n")


def pages(text):
    t = Tree()
    t.feed(text)
    t.close()
    body = find(find(t.root, "html") or t.root, "body") or t.root
    return [p for p in body.kids if not isinstance(p, str) and "data-page" in p.attrs]


def box_of(s):
    box = [int(v) for v in s.attrs.get("data-bbox", "").split(",") if v.strip().lstrip("-").isdigit()]
    return box if len(box) == 4 else None


def is_heading(s, kind, md):
    return kind == "text" and re.fullmatch(r"h[1-6]", s.tag) and md.strip() and "<table>" not in md


def label_of(s, kind):
    return {"header": "Page-header", "footer": "Page-footer"}.get(s.tag, LABELS.get(kind, "Text"))


def read(text):
    """Return a list of (page_number, markdown, items) tuples. Each item is (label, box, text, table_html)."""
    out = []
    for p in pages(text):
        mds, items = [], []
        for s, kind in sections(p):
            md = IMAGE if kind == "image" else markdown_of(s)
            label = label_of(s, kind)
            if is_heading(s, kind, md):
                md, label = "#" * int(s.tag[1]) + " " + " ".join(md.split()), "Section-header"
            if md.strip():
                mds.append(md)
            box = box_of(s)
            if box and box[2] > box[0] and box[3] > box[1]:
                inner = find(s, "table") if kind == "table" else None
                items.append((label, box, " ".join(plain(s).split()), table(inner) if inner is not None else ""))
        out.append((int(p.attrs["data-page"]), "\n\n".join(mds), items))
    return out


def drafts(text):
    """Return a dict mapping each zero-based page index to its list of draft items for Qwen."""
    out = {}
    for p in pages(text):
        items = []
        for s, kind in sections(p):
            md = "" if kind == "image" else markdown_of(s)
            cat = label_of(s, kind)
            if is_heading(s, kind, md):
                md, cat = " ".join(md.split()), "Title" if s.tag == "h1" else "Section-header"
            if not md.strip() and cat != "Picture":
                continue
            item = {"bbox": box_of(s) or [0, 0, 0, 0], "category": cat}
            if md.strip():
                item["text"] = md
            items.append(item)
        out[int(p.attrs["data-page"]) - 1] = items
    return out


def as_json(items):
    return "[\n" + ",\n".join(json.dumps(it, ensure_ascii=False) for it in items) + "\n]"
