package io.github.duongbinh2k1.bloomcast;

import java.util.Objects;

/**
 * Compiles templates with fixed options. Thread-safe; one per application is enough (a Spring
 * singleton bean, for instance). Closing it does not close the templates it compiled.
 *
 * <pre>{@code
 * try (Engine engine = Engine.builder().locale("vi-VN").build();
 *      Template template = engine.compile(Files.readAllBytes(path))) {
 *     byte[] docx = template.render("{\"name\": \"An\"}");
 * }
 * }</pre>
 */
public final class Engine implements AutoCloseable {
    private final Handle handle;

    /** Default options: {@code vi-VN}, lenient, comments stripped, {@code {{ }}} delimiters. */
    public Engine() {
        this(builder());
    }

    private Engine(Builder builder) {
        long id = Native.engineNew(builder.locale, builder.strict, builder.stripComments,
                builder.open, builder.close);
        this.handle = new Handle(this, id);
    }

    public static Builder builder() {
        return new Builder();
    }

    /**
     * Compiles a DOCX, XLSX or PPTX template.
     *
     * @throws BloomcastException when the template has errors ({@code getDiagnostics()} lists them)
     */
    public Template compile(byte[] template) {
        Objects.requireNonNull(template, "template");
        try {
            return new Template(Native.compile(handle.id(), template));
        } finally {
            Handle.fence(this);
        }
    }

    /** Errors and warnings of a template, without throwing on template errors. */
    public LintReport lint(byte[] template) {
        Objects.requireNonNull(template, "template");
        try {
            return LintReport.parse(Native.lintTemplate(handle.id(), template));
        } finally {
            Handle.fence(this);
        }
    }

    /** Frees the native engine; templates compiled from it keep working. Idempotent. */
    @Override
    public void close() {
        handle.close();
    }

    /** Engine options. */
    public static final class Builder {
        private String locale;
        private boolean strict;
        private boolean stripComments = true;
        private String open;
        private String close;

        private Builder() {}

        /** {@code "vi-VN"} (default) or {@code "en-US"}. */
        public Builder locale(String locale) {
            this.locale = locale;
            return this;
        }

        /** Missing or wrong data throws (E011) instead of a warning. */
        public Builder strict(boolean strict) {
            this.strict = strict;
            return this;
        }

        /** Remove the template's comments from the output (default {@code true}). */
        public Builder stripComments(boolean stripComments) {
            this.stripComments = stripComments;
            return this;
        }

        /** Tag delimiters, default {@code {{} and {@code }}}. */
        public Builder delimiters(String open, String close) {
            this.open = Objects.requireNonNull(open, "open");
            this.close = Objects.requireNonNull(close, "close");
            return this;
        }

        /** @throws BloomcastException (E010) for an unknown locale or bad delimiters */
        public Engine build() {
            return new Engine(this);
        }
    }
}
