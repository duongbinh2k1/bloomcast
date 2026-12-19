"""Writes `preset-shapes.bin` from ECMA-376's presetShapeDefinitions.xml.

The preset shape geometries of DrawingML are defined in ECMA-376 Part 1
(Office Open XML), in the electronic insert `presetShapeDefinitions.xml`
(also carried by LibreOffice as
`oox/source/drawingml/customshapes/presetShapeDefinitions.xml`). Only
what drawing needs is kept, one shape a line, and the result is deflated:

    name <TAB> av <TAB> gd <TAB> rect <TAB> path <TAB> path ...

`av` and `gd` are `name=formula` pairs joined by `;`; `rect` is
`l,t,r,b` (empty when absent); each path is `attrs|command|command...`
with attrs `w,h,fill,stroke` (empty when default) and commands
`M x y`, `L x y`, `A wR hR stAng swAng`, `Q x1 y1 x2 y2`,
`C x1 y1 x2 y2 x3 y3` and `Z`.

Run: python3 -I compact_presets.py presetShapeDefinitions.xml preset-shapes.bin
"""

import sys
import xml.etree.ElementTree as ET
import zlib

A = "{http://schemas.openxmlformats.org/drawingml/2006/main}"


def local(tag):
    return tag.split("}", 1)[-1]


def guides(element):
    if element is None:
        return ""
    return ";".join(f"{g.get('name')}={g.get('fmla')}" for g in element.findall(A + "gd"))


def point(pt):
    return f"{pt.get('x')} {pt.get('y')}"


def path(p):
    attrs = ",".join(p.get(k, "") for k in ("w", "h", "fill", "stroke"))
    commands = []
    for c in p:
        kind = local(c.tag)
        pts = c.findall(A + "pt")
        if kind == "moveTo":
            commands.append("M " + point(pts[0]))
        elif kind == "lnTo":
            commands.append("L " + point(pts[0]))
        elif kind == "arcTo":
            commands.append("A " + " ".join(c.get(k) for k in ("wR", "hR", "stAng", "swAng")))
        elif kind == "quadBezTo":
            commands.append("Q " + " ".join(point(q) for q in pts))
        elif kind == "cubicBezTo":
            commands.append("C " + " ".join(point(q) for q in pts))
        elif kind == "close":
            commands.append("Z")
        else:
            raise ValueError(f"unknown path command {kind}")
    return "|".join([attrs] + commands)


def main(source, target):
    root = ET.parse(source).getroot()
    lines = []
    for shape in root:
        rect = shape.find(A + "rect")
        rect = "" if rect is None else ",".join(rect.get(k) for k in "ltrb")
        paths = shape.find(A + "pathLst")
        fields = [
            local(shape.tag),
            guides(shape.find(A + "avLst")),
            guides(shape.find(A + "gdLst")),
            rect,
        ] + [path(p) for p in (paths if paths is not None else [])]
        for field in fields:
            if "\t" in field or "\n" in field:
                raise ValueError(f"separator inside {local(shape.tag)}")
        lines.append("\t".join(fields))
    text = "\n".join(lines).encode()
    deflate = zlib.compressobj(9, zlib.DEFLATED, -15)
    data = deflate.compress(text) + deflate.flush()
    with open(target, "wb") as out:
        out.write(data)
    print(f"{len(lines)} shapes, {len(text)} bytes, {len(data)} deflated")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
