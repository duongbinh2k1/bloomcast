package io.github.duongbinh2k1.bloomcast;

import java.util.List;
import java.util.Map;

/** A template's (and its data's) errors and warnings. */
public final class LintReport {
    private final boolean ok;
    private final List<Diagnostic> errors;
    private final List<Diagnostic> warnings;

    private LintReport(boolean ok, List<Diagnostic> errors, List<Diagnostic> warnings) {
        this.ok = ok;
        this.errors = errors;
        this.warnings = warnings;
    }

    static LintReport parse(String json) {
        Map<?, ?> map = (Map<?, ?>) Json.parse(json);
        return new LintReport(Boolean.TRUE.equals(map.get("ok")),
                Diagnostic.list(map.get("errors")), Diagnostic.list(map.get("warnings")));
    }

    /** No errors (warnings may remain). */
    public boolean isOk() {
        return ok;
    }

    public List<Diagnostic> getErrors() {
        return errors;
    }

    public List<Diagnostic> getWarnings() {
        return warnings;
    }

    @Override
    public String toString() {
        return "LintReport{ok=" + ok + ", errors=" + errors + ", warnings=" + warnings + "}";
    }
}
