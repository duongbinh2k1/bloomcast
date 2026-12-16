package io.github.duongbinh2k1.bloomcast;

import java.util.List;

/**
 * Template errors, data errors in strict mode (E011), bad files and options. Thrown by the native
 * library, which calls the constructor below.
 */
public class BloomcastException extends RuntimeException {
    private static final long serialVersionUID = 1L;

    private final String code;
    private final transient List<Diagnostic> diagnostics;

    BloomcastException(String message, String code, String diagnosticsJson) {
        super(message);
        this.code = code;
        this.diagnostics = Diagnostic.list(Json.parse(diagnosticsJson));
    }

    /** The first error code, e.g. {@code "E001"}. */
    public String getCode() {
        return code;
    }

    /** Errors then warnings; empty for problems that are not about a template's text. */
    public List<Diagnostic> getDiagnostics() {
        return diagnostics;
    }
}
