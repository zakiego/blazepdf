"""Generate the synthetic corpus (adapted from github.com/zakiego/pdf-bench, MIT): PDFs with known text (ground truth) plus stress
and robustness files. Deterministic: the same seed gives byte-identical text.

Usage: uv run --project bench bench/generate.py [names...]   (default: everything except bigtext/bigscan)
"""

from __future__ import annotations

import random
import shutil
import subprocess
from pathlib import Path

from reportlab.lib.pagesizes import A4
from reportlab.lib.styles import ParagraphStyle
from reportlab.lib.units import mm
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.platypus import (
    BaseDocTemplate,
    Frame,
    PageTemplate,
    Paragraph,
    SimpleDocTemplate,
    Table,
    TableStyle,
    PageBreak,
)
from reportlab.lib import colors

ROOT = Path(__file__).resolve().parent / "corpus"
OUT = ROOT / "generated"
DOWNLOAD = ROOT / "download"

WORDS = (
    "the quick brown fox jumps over lazy dog parser stream object page font glyph "
    "table column river mountain harbor engine signal market garden window letter "
    "number system method result value report change design reader writer format "
    "document content layer image vector matrix filter decode encode buffer memory "
    "season winter summer autumn spring morning evening coffee island bridge forest "
    "copper silver golden yellow purple orange simple complex modern ancient careful "
    "measure compare extract render merge split rotate compress archive library "
    "python rust golang java swift ruby node deno bun native binding wrapper "
    "accurate reliable stable quickly slowly between beneath without against toward"
).split()

UNICODE_LINES = [
    "Selamat pagi, saya tinggal di Banjarbaru dan bekerja di Jakarta.",
    "Grüße aus München: die Straße ist schön, Äpfel und Öl kosten mehr.",
    "Ça coûte cher à l'été, garçon; voilà où naît la crème brûlée.",
    "Zażółć gęślą jaźń, pchnąć w tę łódź jeża lub ośm skrzyń fig.",
    "Tiếng Việt có dấu: chúng tôi đang thử nghiệm trích xuất văn bản.",
    "Ελληνικά: η γρήγορη καφέ αλεπού πηδάει πάνω από το σκυλί.",
    "Русский текст: съешь же ещё этих мягких французских булок.",
    "中文文本提取测试，我们正在比较不同的程序库。",
    "日本語のテキスト抽出をテストしています。",
    "한국어 텍스트 추출 테스트입니다.",
    "Symbols: € £ ¥ © ® ™ ± × ÷ ≤ ≥ ≠ ∞ → ← ✓",
]


def sentence(rng: random.Random) -> str:
    n = rng.randint(6, 16)
    words = [rng.choice(WORDS) for _ in range(n)]
    words[0] = words[0].capitalize()
    if rng.random() < 0.3:
        words.insert(rng.randint(1, n - 1), str(rng.randint(1, 99999)))
    return " ".join(words) + rng.choice([".", ".", ".", "?", "!"])


def paragraph(rng: random.Random) -> str:
    return " ".join(sentence(rng) for _ in range(rng.randint(3, 7)))


def write_truth(name: str, text: str) -> None:
    (OUT / f"{name}.txt").write_text(text, encoding="utf-8")


def gen_prose(name: str, pages: int, seed: int) -> None:
    rng = random.Random(seed)
    style = ParagraphStyle("body", fontName="Helvetica", fontSize=11, leading=15)
    story, truth = [], []
    for p in range(pages):
        for _ in range(5):
            para = paragraph(rng)
            truth.append(para)
            story.append(Paragraph(para, style))
        if p < pages - 1:
            story.append(PageBreak())
    SimpleDocTemplate(str(OUT / f"{name}.pdf"), pagesize=A4, title=name).build(story)
    write_truth(name, "\n".join(truth))


UNICODE_FONTS = [
    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    "/usr/share/fonts/truetype/unifont/unifont.ttf",
    "/usr/share/fonts/opentype/unifont/unifont.ttf",
]


def cff_to_truetype(src: str, text: str) -> str:
    """reportlab only embeds TrueType outlines. Subset a CFF font (e.g. GNU
    Unifont's .otf) to the characters we need and convert it to TrueType."""
    from fontTools import subset
    from fontTools.pens.cu2quPen import Cu2QuPen
    from fontTools.pens.ttGlyphPen import TTGlyphPen
    from fontTools.ttLib import TTFont as FTFont, newTable

    font = FTFont(src)
    opts = subset.Options()
    opts.notdef_outline = True
    opts.name_IDs = ["*"]
    sub = subset.Subsetter(opts)
    sub.populate(text=text)
    sub.subset(font)
    order = font.getGlyphOrder()
    glyphs = font.getGlyphSet()
    glyf = newTable("glyf")
    glyf.glyphOrder = order
    glyf.glyphs = {}
    for name in order:
        pen = TTGlyphPen(glyphs)
        glyphs[name].draw(Cu2QuPen(pen, 1.0, reverse_direction=True))
        glyf.glyphs[name] = pen.glyph()
    for t in ("CFF ", "CFF2", "VORG"):
        if t in font:
            del font[t]
    font["glyf"] = glyf
    font["loca"] = newTable("loca")
    maxp = font["maxp"]
    maxp.tableVersion = 0x00010000
    for k in ("maxZones", "maxTwilightPoints", "maxStorage", "maxFunctionDefs", "maxInstructionDefs",
              "maxStackElements", "maxSizeOfInstructions", "maxComponentElements", "maxComponentDepth"):
        setattr(maxp, k, 1 if k == "maxZones" else 0)
    post = font["post"]
    post.formatType = 2.0
    post.extraNames = []
    post.mapping = {}
    post.glyphOrder = order
    font.sfntVersion = "\x00\x01\x00\x00"
    out = str(OUT / "_unicode_subset.ttf")
    font.save(out)
    return out


def gen_unicode(name: str) -> None:
    import glob
    import os

    candidates = [os.environ.get("BLAZEPDF_UNICODE_FONT", "")] + UNICODE_FONTS
    candidates += sorted(glob.glob("/usr/share/fonts/**/unifont*.[ot]tf", recursive=True))
    candidates += sorted(glob.glob(str(ROOT / "fonts" / "*.[ot]tf")))
    text = "".join(sorted(set("".join(UNICODE_LINES))))
    font = None
    for f in candidates:
        if f and Path(f).exists():
            try:
                pdfmetrics.registerFont(TTFont("ArialUnicode", f))
                font = f
                break
            except Exception as e:  # noqa: BLE001 - CFF fonts are not supported by reportlab
                if "postscript outlines" not in str(e):
                    print(f"cannot use {f}: {e}")
                    continue
                try:
                    ttf = cff_to_truetype(f, text)
                    pdfmetrics.registerFont(TTFont("ArialUnicode", ttf))
                    font = f"{f} (converted to TrueType)"
                    break
                except Exception as e2:  # noqa: BLE001
                    print(f"cannot convert {f}: {e2}")
    if font is None:
        print("skipping unicode: no usable Unicode TrueType font (set BLAZEPDF_UNICODE_FONT)")
        return
    print(f"unicode font: {font}")
    style = ParagraphStyle("u", fontName="ArialUnicode", fontSize=12, leading=18)
    story, truth = [], []
    for p in range(5):
        for line in UNICODE_LINES:
            truth.append(line)
            story.append(Paragraph(line.replace("&", "&amp;").replace("<", "&lt;"), style))
        if p < 4:
            story.append(PageBreak())
    SimpleDocTemplate(str(OUT / f"{name}.pdf"), pagesize=A4, title=name).build(story)
    write_truth(name, "\n".join(truth))


def gen_columns(name: str, pages: int, seed: int) -> None:
    """Two-column layout. Truth is left column then right column, page by page."""
    rng = random.Random(seed)
    w, h = A4
    margin, gap = 18 * mm, 8 * mm
    col_w = (w - 2 * margin - gap) / 2
    frames = [
        Frame(margin, margin, col_w, h - 2 * margin, id="left"),
        Frame(margin + col_w + gap, margin, col_w, h - 2 * margin, id="right"),
    ]
    doc = BaseDocTemplate(str(OUT / f"{name}.pdf"), pagesize=A4, title=name)
    doc.addPageTemplates([PageTemplate(id="two", frames=frames)])
    style = ParagraphStyle("c", fontName="Times-Roman", fontSize=10, leading=13)
    # Fill exactly: each column gets a fixed set of short paragraphs that fit.
    story, truth = [], []
    from reportlab.platypus import FrameBreak

    for p in range(pages):
        for col in range(2):
            for _ in range(6):
                para = " ".join(sentence(rng) for _ in range(3))
                truth.append(para)
                story.append(Paragraph(para, style))
            story.append(FrameBreak())
    doc.build(story)
    write_truth(name, "\n".join(truth))


def gen_tables(name: str, seed: int) -> None:
    rng = random.Random(seed)
    story, truth = [], []
    header = ["Region", "Product", "Units", "Price", "Revenue", "Growth"]
    regions = ["North", "South", "East", "West", "Central"]
    products = ["Widget", "Gadget", "Sprocket", "Gizmo", "Doohickey"]
    for t in range(12):
        rows = [header]
        for _ in range(18):
            units = rng.randint(10, 9999)
            price = rng.randint(100, 99999) / 100
            rows.append(
                [
                    rng.choice(regions),
                    rng.choice(products),
                    str(units),
                    f"{price:.2f}",
                    f"{units * price:.2f}",
                    f"{rng.uniform(-30, 60):.1f}%",
                ]
            )
        table = Table(rows)
        table.setStyle(
            TableStyle(
                [
                    ("GRID", (0, 0), (-1, -1), 0.5, colors.grey),
                    ("FONT", (0, 0), (-1, 0), "Helvetica-Bold"),
                    ("FONT", (0, 1), (-1, -1), "Helvetica"),
                ]
            )
        )
        story.append(table)
        if t % 2 == 1:
            story.append(PageBreak())
        truth.extend(" ".join(r) for r in rows)
    SimpleDocTemplate(str(OUT / f"{name}.pdf"), pagesize=A4, title=name).build(story)
    write_truth(name, "\n".join(truth))


def wrap_lines(rng: random.Random, n_paras: int, font: str, size: float, width: float) -> list[list[str]]:
    """Paragraphs as lists of lines, each line a list of words that fits `width`."""
    from reportlab.pdfbase.pdfmetrics import stringWidth

    paras = []
    for _ in range(n_paras):
        words = paragraph(rng).split()
        lines, cur = [], []
        for w in words:
            trial = " ".join(cur + [w])
            if cur and stringWidth(trial, font, size) > width:
                lines.append(cur)
                cur = [w]
            else:
                cur.append(w)
        if cur:
            lines.append(cur)
        paras.append(lines)
    return paras


def gen_nospaces(name: str, pages: int, seed: int) -> None:
    """Every word is placed on its own with no space characters between them,
    the way pdfTeX and many typesetters write text. A good extractor infers the
    spaces from the gaps."""
    from reportlab.pdfbase.pdfmetrics import stringWidth
    from reportlab.pdfgen.canvas import Canvas

    rng = random.Random(seed)
    font, size, leading = "Times-Roman", 11, 15
    w, h = A4
    margin = 20 * mm
    c = Canvas(str(OUT / f"{name}.pdf"), pagesize=A4)
    c.setTitle(name)
    space = stringWidth(" ", font, size)
    truth = []
    for _ in range(pages):
        y = h - margin
        for lines in wrap_lines(rng, 6, font, size, w - 2 * margin):
            for line in lines:
                t = c.beginText()
                t.setFont(font, size)
                x = margin
                for word in line:
                    t.setTextOrigin(x, y)
                    t.textOut(word)
                    x += stringWidth(word, font, size) + space
                c.drawText(t)
                y -= leading
            truth.append(" ".join(" ".join(l) for l in lines))
            y -= leading / 2
        c.showPage()
    c.save()
    write_truth(name, "\n".join(truth))


def gen_shuffled(name: str, pages: int, seed: int) -> None:
    """A plain single column, but the lines are written to the content stream in
    random order. Extractors that follow stream order scramble it; extractors
    that sort by position read it right."""
    from reportlab.pdfgen.canvas import Canvas

    rng = random.Random(seed)
    order_rng = random.Random(seed + 1000)
    font, size, leading = "Helvetica", 11, 15
    w, h = A4
    margin = 20 * mm
    c = Canvas(str(OUT / f"{name}.pdf"), pagesize=A4)
    c.setTitle(name)
    truth = []
    for _ in range(pages):
        placed = []
        y = h - margin
        for lines in wrap_lines(rng, 6, font, size, w - 2 * margin):
            for line in lines:
                placed.append((y, " ".join(line)))
                y -= leading
            truth.append(" ".join(" ".join(l) for l in lines))
            y -= leading / 2
        order_rng.shuffle(placed)
        c.setFont(font, size)
        for y, text in placed:
            c.drawString(margin, y, text)
        c.showPage()
    c.save()
    write_truth(name, "\n".join(truth))


def gen_bigscan(name: str, pages: int, seed: int) -> None:
    """About 200 MB like a scanned book: one large unique JPEG per page, with the
    page's words in an invisible text layer on top, the way OCR software saves scans."""
    import io

    import numpy as np
    from PIL import Image, ImageDraw
    from reportlab.lib.utils import ImageReader
    from reportlab.pdfgen.canvas import Canvas

    rng = random.Random(seed)
    nrng = np.random.default_rng(seed)
    w, h = A4
    px_w, px_h = 2480, 3508  # A4 at 300 DPI, a common scan setting
    c = Canvas(str(OUT / f"{name}.pdf"), pagesize=A4, pageCompression=1)
    c.setTitle(name)
    truth = []
    for _ in range(pages):
        lines = [l for p in wrap_lines(rng, 5, "Helvetica", 11, w - 40 * mm) for l in p]
        # Paper-colored noise with dark text-like bands, saved as a fresh JPEG per page.
        paper = nrng.normal(236, 14, (px_h, px_w, 3)).clip(0, 255).astype("uint8")
        img = Image.fromarray(paper, "RGB")
        draw = ImageDraw.Draw(img)
        for i, line in enumerate(lines[:60]):
            y = 300 + i * 52
            draw.rectangle([236, y, 236 + 30 * len(" ".join(line)), y + 22], fill=(60, 60, 64))
        buf = io.BytesIO()
        img.save(buf, "JPEG", quality=85)
        buf.seek(0)
        c.drawImage(ImageReader(buf), 0, 0, w, h)
        t = c.beginText()
        t.setTextRenderMode(3)  # invisible, like an OCR layer
        t.setFont("Helvetica", 11)
        y = h - 25 * mm
        for line in lines[:60]:
            t.setTextOrigin(20 * mm, y)
            t.textOut(" ".join(line))
            y -= 13
        c.drawText(t)
        truth.append(" ".join(" ".join(l) for l in lines[:60]))
        c.showPage()
    c.save()
    write_truth(name, "\n".join(truth))


def gen_robustness() -> None:
    paper = DOWNLOAD / "1706.03762v7"
    data = paper.read_bytes()
    # Cut the tail: drops the xref table and trailer, forcing a recovery parse.
    (OUT / "truncated.pdf").write_bytes(data[: int(len(data) * 0.9)])
    subprocess.run(
        [
            "qpdf",
            "--encrypt",
            "",
            "owner-secret",
            "256",
            "--",
            str(DOWNLOAD / "p17.pdf"),
            str(OUT / "aes256.pdf"),
        ],
        check=True,
    )


GENERATORS = {
    "prose": lambda: gen_prose("prose", pages=30, seed=1),
    "unicode": lambda: gen_unicode("unicode"),
    "columns": lambda: gen_columns("columns", pages=8, seed=2),
    "tables": lambda: gen_tables("tables", seed=3),
    "nospaces": lambda: gen_nospaces("nospaces", pages=10, seed=5),
    "shuffled": lambda: gen_shuffled("shuffled", pages=10, seed=6),
    "huge": lambda: gen_prose("huge", pages=2000, seed=4),
    "robustness": gen_robustness,
    "bigtext": lambda: gen_prose("bigtext", pages=60000, seed=8),  # about 100 MB of text
    "bigscan": lambda: gen_bigscan("bigscan", pages=72, seed=7),  # about 200 MB of scans
}


def main() -> None:
    import sys

    only = sys.argv[1:]
    default = [n for n in GENERATORS if n not in ("bigtext", "bigscan")]
    OUT.mkdir(parents=True, exist_ok=True)
    for name, fn in GENERATORS.items():
        if name in (only or default):
            if name == "robustness" and not (DOWNLOAD / "p17.pdf").exists():
                print("skipping robustness: run bench/fetch.py first")
                continue
            fn()
    for f in sorted(OUT.iterdir()):
        print(f"{f.name:20} {f.stat().st_size:>12,}")


if __name__ == "__main__":
    main()
