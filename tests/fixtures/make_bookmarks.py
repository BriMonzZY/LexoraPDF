"""Add local PDF outline destinations to reader.pdf using pypdf 6."""

from pathlib import Path

from pypdf import PdfReader, PdfWriter
from pypdf.generic import Fit, NameObject, TextStringObject

root = Path(__file__).resolve().parent
writer = PdfWriter()
writer.append(root / "reader.pdf", import_outline=False)
writer.add_metadata({"/Title": "Field Notes | Reading on screen"})
add = writer.add_outline_item

reading = add("01  屏幕阅读", 0)
measure = add("行长对比", 0, reading, fit=Fit.fit_horizontally(510))
add("短行、中行与长行", 0, measure, fit=Fit.xyz(48, 497))
add("段落与留白", 0, reading, fit=Fit.xyz(48, 280))

# Include both direct /Dest entries and /GoTo actions. The last group
# has no destination of its own, and one child uses a named destination.
columns = add("02  双栏阅读", 1)
entry = columns.get_object()
entry[NameObject("/Dest")] = entry.pop("/A").get_object()["/D"]
add("中文选区", 1, columns, fit=Fit.xyz(44, 466))
add("英文段落", 1, columns, fit=Fit.fit_horizontally(317))

layout = add("03  版面示例", None)
writer.add_named_destination("landscape", 2, fit=Fit.fit())
rotated = add("横向页面", 2, layout)
rotated.get_object()["/A"][NameObject("/D")] = TextStringObject("landscape")
add("图表示例", 3, layout)
out = root / "bookmarks.pdf"
writer.write(out)
assert len(PdfReader(out).pages) == 4
print(out)
