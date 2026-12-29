"""Opposite columns are drawn in alternating order on each baseline."""

from pathlib import Path

from reportlab.lib.colors import HexColor
from reportlab.pdfgen.canvas import Canvas

path = Path(__file__).with_name("columns.pdf")
c = Canvas(str(path), pagesize=(540, 400), invariant=True)
c.setTitle("Field Notes | Two columns")
c.setFillColor(HexColor("#1264C1"))
c.setFont("Helvetica-Bold", 11)
c.drawString(44, 350, "FIELD NOTES     /     READING ORDER")
c.setFillColor(HexColor("#132D47"))
c.setFont("Times-Bold", 30)
c.drawString(44, 290, "Two columns")
c.setFont("Helvetica", 15)
for i, (left, right) in enumerate(
    [
        ("Left column only.", "Right column only."),
        ("Keep these lines together.", "Separate reading order."),
        ("Read from top to bottom.", "Start a new paragraph."),
    ]
):
    c.drawString(44, 222 - i * 30, left)
    c.drawString(286, 222 - i * 30, right)
c.setStrokeColor(HexColor("#ADBED1"))
c.line(44, 78, 496, 78)
c.setFillColor(HexColor("#506880"))
c.setFont("Helvetica", 11)
c.drawString(44, 52, "Reading on screen")
c.save()
