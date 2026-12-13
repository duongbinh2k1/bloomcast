from typing import Any, Literal, Mapping, Optional, Tuple, TypedDict

class TableCell(TypedDict):
    table: int
    row: int
    cell: int

class Location(TypedDict):
    part: str
    #: 1-based; 0 for data problems found while rendering.
    paragraph: int
    table: Optional[TableCell]
    snippet: str

class Diagnostic(TypedDict):
    #: `E…` errors, `W…` warnings (docs/en/guide/templates.md §9).
    code: str
    message: str
    location: Location

class LintReport(TypedDict):
    ok: bool
    errors: list[Diagnostic]
    warnings: list[Diagnostic]

#: JSON values, plus `bytes` (image data, sent as base64), `Decimal` (exact
#: text for `number`/`money`), `date`/`datetime` (ISO text for `date`) and
#: tuples (lists).
Data = Mapping[str, Any]

class BloomcastError(Exception):
    """Template errors, data errors in strict mode, bad files and options."""

    #: First error code, e.g. "E001".
    code: str
    #: Errors then warnings.
    diagnostics: list[Diagnostic]

class Template:
    """A compiled template, reusable and safe to render from several threads."""

    def render(self, data: Optional[Data] = None) -> bytes:
        """The rendered DOCX (warnings are dropped; see `render_with_report`)."""
    def render_with_report(
        self, data: Optional[Data] = None
    ) -> Tuple[bytes, list[Diagnostic]]: ...
    def lint(self, data: Optional[Data] = None) -> LintReport:
        """Compile warnings; with `data`, also its problems against what the
        template expects (W101 missing, W102 wrong type; E011 in strict mode),
        located by JSON Pointer, including tags a condition would skip."""
    def schema(self) -> dict[str, Any]:
        """The JSON Schema (draft 2020-12) of the data the template expects."""

class Engine:
    def __init__(
        self,
        *,
        locale: Optional[Literal["vi-VN", "en-US"] | str] = None,
        strict: bool = False,
        strip_comments: bool = True,
        delimiters: Optional[Tuple[str, str]] = None,
    ) -> None: ...
    def compile(self, template: bytes) -> Template:
        """Raises `BloomcastError` when the template has errors."""
    def lint(self, template: bytes) -> LintReport:
        """Errors and warnings without raising on template errors."""

def version() -> str: ...
