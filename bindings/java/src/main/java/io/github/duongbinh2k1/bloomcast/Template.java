package io.github.duongbinh2k1.bloomcast;

import java.util.Map;

/**
 * A compiled template: compile once, render many times, from any number of threads at once.
 *
 * <p>Data is a JSON object, given as text, UTF-8 bytes or a {@code Map} ({@code null} meaning
 * {@code {}}). Maps may hold strings, numbers, booleans, nested maps, lists and arrays, and also
 * {@code BigDecimal} (kept exact for {@code number}/{@code money}), {@code byte[]} (picture bytes,
 * sent as base64), {@code java.time} values and {@code Date} (ISO text, read by {@code date}).
 *
 * <p>Rendering runs in native code: it holds no JVM lock, but it pins a virtual thread for its
 * duration, and the memory it uses is outside the Java heap ({@code -Xmx}).
 */
public final class Template implements AutoCloseable {
    private final Handle handle;

    Template(long id) {
        this.handle = new Handle(this, id);
    }

    /** {@code "docx"}, {@code "xlsx"} or {@code "pptx"}: the format {@code render} returns. */
    public String getFormat() {
        try {
            return Native.format(handle.id());
        } finally {
            Handle.fence(this);
        }
    }

    /** Renders with no data. */
    public byte[] render() {
        try {
            return Native.render(handle.id(), null);
        } finally {
            Handle.fence(this);
        }
    }

    /**
     * The rendered document; data warnings are dropped (see {@link #renderWithReport(String)}).
     *
     * @throws BloomcastException data errors in strict mode (E011)
     * @throws IllegalArgumentException when the text is not a JSON object
     */
    public byte[] render(String json) {
        try {
            return Native.render(handle.id(), Json.text(json));
        } finally {
            Handle.fence(this);
        }
    }

    /** As {@link #render(String)}, from UTF-8 JSON bytes. */
    public byte[] render(byte[] json) {
        try {
            return Native.render(handle.id(), json);
        } finally {
            Handle.fence(this);
        }
    }

    public byte[] render(Map<String, ?> data) {
        try {
            return Native.render(handle.id(), Json.data(data));
        } finally {
            Handle.fence(this);
        }
    }

    public RenderReport renderWithReport(String json) {
        try {
            return report(Native.renderWithReport(handle.id(), Json.text(json)));
        } finally {
            Handle.fence(this);
        }
    }

    public RenderReport renderWithReport(byte[] json) {
        try {
            return report(Native.renderWithReport(handle.id(), json));
        } finally {
            Handle.fence(this);
        }
    }

    public RenderReport renderWithReport(Map<String, ?> data) {
        try {
            return report(Native.renderWithReport(handle.id(), Json.data(data)));
        } finally {
            Handle.fence(this);
        }
    }

    /** The template's warnings. */
    public LintReport lint() {
        try {
            return LintReport.parse(Native.lintData(handle.id(), null));
        } finally {
            Handle.fence(this);
        }
    }

    /**
     * The template's warnings and the data's problems against what it expects (W101 missing,
     * W102 wrong type; E011 in strict mode), located by JSON Pointer, including tags a condition
     * would skip.
     */
    public LintReport lint(String json) {
        try {
            byte[] data = Json.text(json == null ? "{}" : json);
            return LintReport.parse(Native.lintData(handle.id(), data));
        } finally {
            Handle.fence(this);
        }
    }

    public LintReport lint(Map<String, ?> data) {
        byte[] json = data == null ? Json.text("{}") : Json.data(data);
        try {
            return LintReport.parse(Native.lintData(handle.id(), json));
        } finally {
            Handle.fence(this);
        }
    }

    /** The JSON Schema (draft 2020-12) of the data the template expects, as JSON text. */
    public String schema() {
        try {
            return Native.schema(handle.id());
        } finally {
            Handle.fence(this);
        }
    }

    /** Frees the native template. Idempotent; the template cannot be used afterwards. */
    @Override
    public void close() {
        handle.close();
    }

    private static RenderReport report(Object[] pair) {
        return new RenderReport((byte[]) pair[0], Diagnostic.list(Json.parse((String) pair[1])));
    }
}
