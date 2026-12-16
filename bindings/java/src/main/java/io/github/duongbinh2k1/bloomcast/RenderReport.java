package io.github.duongbinh2k1.bloomcast;

import java.util.List;

/** A rendered document with the data warnings (W101 missing, W102 wrong type) met on the way. */
public final class RenderReport {
    private final byte[] document;
    private final List<Diagnostic> warnings;

    RenderReport(byte[] document, List<Diagnostic> warnings) {
        this.document = document;
        this.warnings = warnings;
    }

    /** The output, in the template's format ({@link Template#getFormat()}). */
    public byte[] getDocument() {
        return document;
    }

    public List<Diagnostic> getWarnings() {
        return warnings;
    }
}
