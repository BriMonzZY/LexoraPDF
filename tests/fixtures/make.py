"""Regenerate the small reader fixture or the optional 600-page stress file."""

import argparse
from pathlib import Path

from reportlab.lib.colors import HexColor
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.cidfonts import UnicodeCIDFont
from reportlab.pdfgen.canvas import Canvas

parser = argparse.ArgumentParser()
parser.add_argument("--stress", action="store_true")
args = parser.parse_args()
root = Path(__file__).resolve().parent
pdfmetrics.registerFont(UnicodeCIDFont("STSong-Light"))
out = (
    root.parents[1] / "target" / "长文档 600.pdf"
    if args.stress
    else root / "reader.pdf"
)
out.parent.mkdir(exist_ok=True)
c = Canvas(str(out), pagesize=(612, 792), invariant=True)
c.setTitle("Field Notes | Reading on screen")
ink, blue, gray = "#132D47", "#1264C1", "#506880"


def label(x, y, text, size=12, font="Helvetica", color=ink):
    c.setFillColor(HexColor(color))
    c.setFont(font, size)
    c.drawString(x, y, text)


def rule(x, y, w, h, color):
    c.setFillColor(HexColor(color))
    c.rect(x, y, w, h, fill=1, stroke=0)


def page_one(n):
    c.setPageSize((612, 792))
    rule(48, 740, 11, 11, blue)
    label(
        67, 741, "FIELD NOTES     /     DIGITAL TYPOGRAPHY", 10, "Helvetica-Bold", blue
    )
    label(480, 741, f"ISSUE  {n:02}     /     01", 10, "Helvetica", gray)
    rule(48, 723, 516, 0.7, "#ADBED1")
    label(48, 663, "Reading on screen", 42, "Times-Bold")
    label(
        49,
        630,
        "How line length and spacing shape the way we read.",
        17,
        "Times-Italic",
        gray,
    )
    label(49, 584, "A page is a sequence of small decisions.", 15)
    label(49, 560, "Each line gives the eye a place to land.", 15)
    label(49, 536, "The next line needs to be easy to find.", 15)
    rule(48, 304, 516, 192, "#EFF5FC")
    label(68, 466, "01     /     A SINGLE MEASURE", 10, "Helvetica-Bold", blue)
    for i, (s, w, color) in enumerate(
        [("Short", 145, "#7CADED"), ("Medium", 260, blue), ("Long", 365, "#7791AD")]
    ):
        y = 421 - i * 40
        label(68, y, s, 11, "Helvetica", gray)
        rule(136, y - 1, w, 10, color)
        label(510, y, str(round(w / 5)), 11, "Helvetica-Bold")
    label(68, 316, "Illustrative line lengths in characters", 10, "Helvetica", gray)
    for i, (title, lines) in enumerate(
        [
            (
                "A steady rhythm",
                [
                    "Read one sentence at a time. Notice",
                    "where your eyes pause, then look for",
                    "the start of the following line.",
                    "",
                    "When the measure becomes too long,",
                    "a reader may lose the return path.",
                ],
            ),
            (
                "Room for the eye",
                [
                    "The space around a paragraph helps",
                    "separate a new idea from the last one.",
                    "Margins also frame the line itself.",
                    "",
                    "Look at the same page at two scales.",
                    "The lines stay together as you zoom.",
                ],
            ),
        ]
    ):
        x = 48 + i * 270
        label(x, 256, title, 18, "Times-Bold")
        for j, line in enumerate(lines):
            label(x, 229 - 18 * j, line, 12, "Helvetica", ink)
    rule(48, 74, 516, 0.7, "#ADBED1")
    label(48, 48, "FIELD NOTES", 9, "Helvetica-Bold", blue)
    label(546, 48, str(n), 10, "Helvetica-Bold", gray)
    c.showPage()


def other_pages():
    c.setPageSize((540, 620))
    label(44, 566, "02    /    TWO COLUMNS", 11, "Helvetica-Bold", blue)
    label(44, 508, "双栏阅读", 32, "STSong-Light")
    rule(44, 486, 452, 1, blue)
    for x, lines in [
        (44, ["沿着左栏阅读第一行。", "第二行仍在同一栏。", "中文选区可以复制。"]),
        (286, ["这是独立的右栏。", "两栏之间留有空白。", "缩放后文字位置保持一致。"]),
    ]:
        for j, t in enumerate(lines):
            label(x, 436 - j * 31, t, 15, "STSong-Light")
    label(44, 290, "Left column only.", 14)
    label(44, 265, "Keep these lines together.", 14)
    label(286, 290, "Right column only.", 14)
    label(286, 265, "Separate reading order.", 14)
    rule(44, 88, 452, 1, "#ADBED1")
    label(44, 52, "FIELD NOTES     /     02", 10, "Helvetica-Bold", blue)
    c.showPage()
    c.setPageRotation(90)
    c.setPageSize((680, 420))
    c.translate(420, 0)
    c.rotate(90)
    label(42, 362, "03    /    LANDSCAPE", 10, "Helvetica-Bold", blue)
    label(42, 280, "A rotated page", 35, "Times-Bold")
    label(42, 220, "Rotate the page, keep the words.", 16)
    rule(42, 190, 584, 1, blue)
    c.showPage()
    c.setPageRotation(0)
    c.setPageSize((460, 350))
    for i, color in enumerate([ink, blue, "#90C3F6", "#DBEAF8"]):
        rule(52 + 90 * i, 72, 86, 80 + 40 * i, color)
    c.showPage()


if args.stress:
    for i in range(600):
        key = f"page-{i + 1}"
        c.bookmarkPage(key)
        c.addOutlineEntry(f"阅读笔记 {i + 1:03}", key, level=0 if i % 10 == 0 else 1)
        page_one(i + 1)
else:
    page_one(1)
    other_pages()
c.save()
print(out)
