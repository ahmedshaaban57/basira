"""Turns the guides (Markdown) into Word files beside them.

    pip install python-docx
    python scripts/make_docs.py

It knows only the Markdown that the guides use: headings, paragraphs, lists,
tables, pictures, code blocks, **bold** and `code`. A file whose first line is
<div dir="rtl"> is written from right to left, with its code from left to right.
"""
import re
import sys
from pathlib import Path

from docx import Document
from docx.enum.text import WD_ALIGN_PARAGRAPH
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Cm, Pt, RGBColor

ROOT = Path(__file__).resolve().parent.parent
GUIDES = [*sorted((ROOT / "how-to-use").glob("*.md")), *sorted((ROOT / "how-we-make").glob("*.md"))]
ACCENT = RGBColor(0x43, 0x38, 0xCA)
# English words inside Arabic text, with what belongs to them.
WORD = r"[A-Za-z0-9](?:[A-Za-z0-9_.\\/:+#%&'’-]*[A-Za-z0-9_+#%])?"
LATIN = re.compile(
    rf'"[^"\u0600-\u06ff]*[A-Za-z][^"\u0600-\u06ff]*"|(?=[A-Za-z]|[0-9]+-[A-Z]){WORD}(?:(?:,| &)? {WORD})*\??'
)


def add(parent, tag, **values):
    """Adds a Word setting that python-docx has no name for."""
    item = OxmlElement(tag)
    for key, value in values.items():
        item.set(qn(f"w:{key}"), str(value))
    parent.append(item)
    return item


def shade(properties, colour):
    add(properties, "w:shd", val="clear", color="auto", fill=colour)


class Writer:
    def __init__(self, path):
        self.path = path
        self.lines = path.read_text("utf-8").splitlines()
        self.rtl = self.lines[0].strip() == '<div dir="rtl">'
        self.doc = Document()
        page = self.doc.sections[0]
        page.page_width, page.page_height = Cm(21), Cm(29.7)
        for side in ("left_margin", "right_margin", "top_margin", "bottom_margin"):
            setattr(page, side, Cm(2))
        self.width = page.page_width - page.left_margin - page.right_margin
        normal = self.doc.styles["Normal"]
        normal.font.name, normal.font.size = "Segoe UI", Pt(11)
        fonts = normal.element.get_or_add_rPr().get_or_add_rFonts()
        fonts.set(qn("w:cs"), "Segoe UI")
        add(normal.element.rPr, "w:szCs", val=22)
        normal.paragraph_format.space_after = Pt(6)
        for level, size in ((1, 22), (2, 16), (3, 13)):
            style = self.doc.styles[f"Heading {level}"]
            style.font.name, style.font.size, style.font.color.rgb = "Segoe UI", Pt(size), ACCENT
            rpr = style.element.get_or_add_rPr()
            fonts = rpr.get_or_add_rFonts()
            for name in list(fonts.attrib):
                if "theme" in name.lower():
                    del fonts.attrib[name]
            fonts.set(qn("w:cs"), "Segoe UI")
            add(rpr, "w:bCs")
            add(rpr, "w:szCs", val=size * 2)
        self.page_numbers(page)

    def page_numbers(self, page):
        paragraph = page.footer.paragraphs[0]
        paragraph.alignment = WD_ALIGN_PARAGRAPH.CENTER
        for kind, text in (("begin", ""), (None, "PAGE"), ("end", "")):
            run = paragraph.add_run()._r
            if kind:
                add(run, "w:fldChar", fldCharType=kind)
            else:
                add(run, "w:instrText").text = text

    def direct(self, paragraph):
        if self.rtl:
            add(paragraph._p.get_or_add_pPr(), "w:bidi")
        return paragraph

    def run(self, paragraph, text, bold=False, code=False, rtl=False):
        text = text.replace("SHA-256", "SHA\u2011256")  # Never broken over two lines.
        if self.rtl and not rtl and not (text[:1].isalnum() and text[-1:].isalnum()):
            text = f"\u200e{text}\u200e"  # Keeps the signs in place: C++ and not ++C.
        run = paragraph.add_run(text)
        properties = run._r.get_or_add_rPr()
        if code:
            run.font.name, run.font.size = "Consolas", Pt(9.5)
            shade(properties, "EEF0FA")
        if bold:
            run.bold = True
            add(properties, "w:bCs")
        if rtl:
            add(properties, "w:rtl")

    def text(self, paragraph, text, bold=False):
        for part in re.split(r"(\*\*.+?\*\*|`[^`]+`)", text):
            if part.startswith("**"):
                self.text(paragraph, part[2:-2], True)
            elif part.startswith("`"):
                self.run(paragraph, part[1:-1], bold, code=True)
            elif self.rtl:
                at = 0
                for found in LATIN.finditer(part):
                    if found.start() > at:
                        self.run(paragraph, part[at : found.start()], bold, rtl=True)
                    self.run(paragraph, found[0], bold)
                    at = found.end()
                if part[at:]:
                    self.run(paragraph, part[at:], bold, rtl=True)
            elif part:
                self.run(paragraph, part, bold)

    def paragraph(self, text, style=None, mark=None, depth=0):
        paragraph = self.direct(self.doc.add_paragraph(style=style))
        if mark:
            hang = 480
            indent = {"start": hang * (depth + 1), "hanging": hang}
            add(paragraph._p.get_or_add_pPr(), "w:ind", **indent)
            self.run(paragraph, mark + "\t", rtl=self.rtl)
            paragraph.paragraph_format.space_after = Pt(3)
        self.text(paragraph, text)
        return paragraph

    def code(self, lines):
        """Always from left to right, also in an Arabic guide."""
        table = self.doc.add_table(rows=1, cols=1)
        cell = table.cell(0, 0)
        shade(cell._tc.get_or_add_tcPr(), "EEF0FA")
        paragraph = cell.paragraphs[0]
        paragraph.paragraph_format.space_after = Pt(0)
        for i, line in enumerate(lines):
            run = paragraph.add_run(line)
            run.font.name, run.font.size = "Consolas", Pt(9)
            if i < len(lines) - 1:
                run.add_break()
        self.doc.add_paragraph().paragraph_format.space_after = Pt(2)

    def table(self, rows):
        cells = [[c.strip() for c in re.split(r"(?<!\\)\|", r.strip().strip("|"))] for r in rows]
        head, body = cells[0], cells[2:]
        table = self.doc.add_table(rows=0, cols=len(head))
        table.style = "Table Grid"
        if self.rtl:
            add(table._tbl.tblPr, "w:bidiVisual")
        for number, row in enumerate([head, *body]):
            line = table.add_row()
            add(line._tr.get_or_add_trPr(), "w:cantSplit")
            if number == 0:
                add(line._tr.trPr, "w:tblHeader")
            for cell, text in zip(line.cells, row, strict=True):
                paragraph = self.direct(cell.paragraphs[0])
                paragraph.paragraph_format.space_after = Pt(2)
                self.text(paragraph, text.replace("\\|", "|"), bold=number == 0)
                # The heading row, and all of a short table, stay on one page.
                paragraph.paragraph_format.keep_with_next = number == 0 or number < len(body) <= 9
                if number == 0:
                    shade(cell._tc.get_or_add_tcPr(), "E0E7FF")
        self.doc.add_paragraph().paragraph_format.space_after = Pt(2)

    def picture(self, alt, name):
        paragraph = self.doc.add_paragraph()
        paragraph.alignment = WD_ALIGN_PARAGRAPH.CENTER
        paragraph.paragraph_format.keep_with_next = True
        shape = paragraph.add_run().add_picture(str(self.path.parent / name))
        shape._inline.docPr.set("descr", alt)
        most = min(self.width / shape.width, Cm(10) / shape.height, 1)
        shape.width, shape.height = int(shape.width * most), int(shape.height * most)
        caption = self.direct(self.doc.add_paragraph())
        caption.alignment = WD_ALIGN_PARAGRAPH.CENTER
        self.text(caption, alt)

    def write(self):
        lines, at = self.lines, 0
        while at < len(lines):
            line = lines[at]
            at += 1
            if not line.strip() or re.fullmatch(r"\s*</?div.*>\s*", line):
                continue
            if line.startswith("```"):
                end = lines.index("```", at)
                self.code(lines[at:end])
                at = end + 1
            elif found := re.match(r"(#{1,3}) (.+)", line):
                self.paragraph(found[2], f"Heading {len(found[1])}")
            elif line.startswith("|"):
                rows = [line]
                while at < len(lines) and lines[at].startswith("|"):
                    rows.append(lines[at])
                    at += 1
                self.table(rows)
            elif found := re.fullmatch(r"!\[(.+)\]\((.+)\)", line.strip()):
                self.picture(found[1], found[2])
            else:
                found = re.match(r"( *)([-*]|\d+\.) (.+)", line)
                text = [found[3] if found else line.strip()]
                plain = r"\s*([-*] |\d+\. |#|\||```|!\[|</?div)"
                while at < len(lines) and lines[at].strip() and not re.match(plain, lines[at]):
                    text.append(lines[at].strip())
                    at += 1
                mark = found and ("•" if found[2] in "-*" else found[2])
                self.paragraph(" ".join(text), mark=mark, depth=len(found[1]) // 2 if found else 0)
        self.doc.core_properties.title = next(l[2:] for l in lines if l.startswith("# "))
        self.doc.core_properties.author = "Basira"
        out = self.path.with_suffix(".docx")
        self.doc.save(out)
        return out


if __name__ == "__main__":
    for guide in [Path(a).resolve() for a in sys.argv[1:]] or GUIDES:
        print(Writer(guide).write().relative_to(ROOT))
