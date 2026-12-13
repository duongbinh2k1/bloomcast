"""Fill JSON data into DOCX templates, keeping their formatting.

    import docgen
    engine = docgen.Engine(locale="vi-VN")
    template = engine.compile(open("template.docx", "rb").read())
    docx = template.render({"customer": {"name": "Nguyễn Văn A"}})

See docs/07-api.md (Python) and docs/04-template-syntax.md.
"""

from ._native import DocgenError, Engine, Template, version

__all__ = ["DocgenError", "Engine", "Template", "version"]
__version__ = version()
