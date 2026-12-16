package io.github.duongbinh2k1.bloomcast;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Map;

/** An error ({@code E…}) or warning ({@code W…}); codes in {@code docs/en/guide/templates.md} §9. */
public final class Diagnostic {
    private final String code;
    private final String message;
    private final Location location;

    Diagnostic(String code, String message, Location location) {
        this.code = code;
        this.message = message;
        this.location = location;
    }

    public String getCode() {
        return code;
    }

    public String getMessage() {
        return message;
    }

    public Location getLocation() {
        return location;
    }

    public boolean isError() {
        return code.startsWith("E");
    }

    @Override
    public String toString() {
        return code + " " + message + " — " + location;
    }

    static List<Diagnostic> list(Object json) {
        if (!(json instanceof List)) {
            return Collections.emptyList();
        }
        List<Diagnostic> out = new ArrayList<>();
        for (Object item : (List<?>) json) {
            Map<?, ?> map = (Map<?, ?>) item;
            out.add(new Diagnostic(
                    (String) map.get("code"),
                    (String) map.get("message"),
                    Location.of((Map<?, ?>) map.get("location"))));
        }
        return Collections.unmodifiableList(out);
    }

    /** Where a diagnostic is in the template. */
    public static final class Location {
        private final String part;
        private final int paragraph;
        private final TableCell table;
        private final String snippet;

        Location(String part, int paragraph, TableCell table, String snippet) {
            this.part = part;
            this.paragraph = paragraph;
            this.table = table;
            this.snippet = snippet;
        }

        static Location of(Map<?, ?> map) {
            if (map == null) {
                return new Location("", 0, null, "");
            }
            Map<?, ?> cell = (Map<?, ?>) map.get("table");
            TableCell table = cell == null
                    ? null
                    : new TableCell(number(cell.get("table")), number(cell.get("row")),
                            number(cell.get("cell")));
            return new Location((String) map.get("part"), number(map.get("paragraph")), table,
                    (String) map.get("snippet"));
        }

        private static int number(Object value) {
            return value instanceof Number ? ((Number) value).intValue() : 0;
        }

        /** Part name, e.g. {@code word/document.xml}. */
        public String getPart() {
            return part;
        }

        /** 1-based; 0 for data problems found while rendering. */
        public int getParagraph() {
            return paragraph;
        }

        /** The innermost table cell holding the paragraph, or {@code null}. */
        public TableCell getTable() {
            return table;
        }

        /** Surrounding text, to find the spot in Word. */
        public String getSnippet() {
            return snippet;
        }

        @Override
        public String toString() {
            StringBuilder out = new StringBuilder(part);
            if (paragraph > 0) {
                out.append(", paragraph ").append(paragraph);
            }
            if (table != null) {
                out.append(", ").append(table);
            }
            if (snippet != null && !snippet.isEmpty()) {
                out.append(": \"").append(snippet).append('"');
            }
            return out.toString();
        }
    }

    /** A table cell, 1-based; {@code table} counts tables in document order within the part. */
    public static final class TableCell {
        private final int table;
        private final int row;
        private final int cell;

        TableCell(int table, int row, int cell) {
            this.table = table;
            this.row = row;
            this.cell = cell;
        }

        public int getTable() {
            return table;
        }

        public int getRow() {
            return row;
        }

        public int getCell() {
            return cell;
        }

        @Override
        public String toString() {
            return "table " + table + ", row " + row + ", cell " + cell;
        }
    }
}
