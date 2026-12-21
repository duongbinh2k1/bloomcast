"""Writes `table-styles.bin` from the built-in table styles of SpreadsheetML.

Excel does not write its built-in table styles (`TableStyleLight1` to
`TableStyleDark11`) into a workbook: a table only names one. Their
definitions are those of ECMA-376 Part 1's `presetTableStyles.xml`
(© Ecma International), as carried by Apache POI (Apache-2.0) at
`poi-ooxml/src/main/resources/org/apache/poi/xssf/usermodel/presetTableStyles.xml`.
Only the 60 table styles are kept (not the pivot table styles), with their
differential formats and style elements, whitespace dropped, deflated:

    <styles><TableStyleMedium2><dxfs>…</dxfs><tableStyle …>…</tableStyle>
    </TableStyleMedium2>…</styles>

In that file `dxfId` counts from one.

Run: python3 -I compact_table_styles.py presetTableStyles.xml table-styles.bin
"""

import sys
import xml.etree.ElementTree as ET
import zlib


def strip(element):
    element.text = None if element.text is None or not element.text.strip() else element.text
    element.tail = None
    for child in element:
        strip(child)


def main(source, target):
    root = ET.parse(source).getroot()
    out = ET.Element("styles")
    for preset in root:
        if not preset.tag.startswith("TableStyle"):
            continue
        kept = ET.SubElement(out, preset.tag)
        kept.append(preset.find("dxfs"))
        style = preset.find("tableStyles/tableStyle")
        for attr in ("pivot", "count"):
            style.attrib.pop(attr, None)
        kept.append(style)
    strip(out)
    data = ET.tostring(out, encoding="unicode").encode()
    packed = zlib.compress(data, 9)[2:-4]  # raw deflate
    with open(target, "wb") as f:
        f.write(packed)
    print(f"{len(out)} styles, {len(data)} bytes, {len(packed)} deflated")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
