package io.github.duongbinh2k1.bloomcast;

import java.lang.reflect.Array;
import java.math.BigDecimal;
import java.math.BigInteger;
import java.nio.charset.StandardCharsets;
import java.time.temporal.TemporalAccessor;
import java.util.ArrayList;
import java.util.Base64;
import java.util.Date;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Just enough JSON for the binding, so it needs no library: writing the data maps callers pass,
 * and reading the reports the native side returns.
 */
final class Json {
    /** Deeper data is a mistake or a cycle (a map containing itself). */
    static final int MAX_DEPTH = 128;

    private Json() {}

    /** UTF-8 JSON of a data map, {@code null} meaning {@code {}}. */
    static byte[] data(Map<String, ?> data) {
        if (data == null) {
            return null;
        }
        StringBuilder out = new StringBuilder();
        write(out, data, 0);
        return out.toString().getBytes(StandardCharsets.UTF_8);
    }

    static byte[] text(String json) {
        return json == null ? null : json.getBytes(StandardCharsets.UTF_8);
    }

    /**
     * Beyond JSON's types: {@code BigDecimal}/{@code BigInteger} become their exact text (read by
     * {@code number}/{@code money}), {@code byte[]} base64 (image data), dates and times their ISO
     * text (read by {@code date}), enums their name, arrays and iterables lists.
     */
    private static void write(StringBuilder out, Object value, int depth) {
        if (depth > MAX_DEPTH) {
            throw new IllegalArgumentException(
                    "data is nested more than " + MAX_DEPTH + " levels deep (or contains itself)");
        }
        if (value == null) {
            out.append("null");
        } else if (value instanceof String || value instanceof Character) {
            string(out, value.toString());
        } else if (value instanceof Boolean) {
            out.append(value);
        } else if (value instanceof BigDecimal) {
            string(out, ((BigDecimal) value).toPlainString());
        } else if (value instanceof BigInteger) {
            string(out, value.toString());
        } else if (value instanceof Double || value instanceof Float) {
            double d = ((Number) value).doubleValue();
            if (Double.isNaN(d) || Double.isInfinite(d)) {
                throw new IllegalArgumentException("data holds NaN or infinity");
            }
            out.append(value);
        } else if (value instanceof Number) {
            out.append(((Number) value).longValue());
        } else if (value instanceof byte[]) {
            string(out, Base64.getEncoder().encodeToString((byte[]) value));
        } else if (value instanceof TemporalAccessor) {
            string(out, value.toString());
        } else if (value instanceof Date) {
            string(out, ((Date) value).toInstant().toString());
        } else if (value instanceof Enum) {
            string(out, ((Enum<?>) value).name());
        } else if (value instanceof Map) {
            out.append('{');
            boolean first = true;
            for (Map.Entry<?, ?> entry : ((Map<?, ?>) value).entrySet()) {
                if (!(entry.getKey() instanceof String)) {
                    throw new IllegalArgumentException("data keys must be strings, found "
                            + (entry.getKey() == null ? "null" : entry.getKey().getClass().getName()));
                }
                if (!first) {
                    out.append(',');
                }
                first = false;
                string(out, (String) entry.getKey());
                out.append(':');
                write(out, entry.getValue(), depth + 1);
            }
            out.append('}');
        } else if (value instanceof Iterable) {
            out.append('[');
            boolean first = true;
            for (Object item : (Iterable<?>) value) {
                if (!first) {
                    out.append(',');
                }
                first = false;
                write(out, item, depth + 1);
            }
            out.append(']');
        } else if (value.getClass().isArray()) {
            out.append('[');
            int length = Array.getLength(value);
            for (int i = 0; i < length; i++) {
                if (i > 0) {
                    out.append(',');
                }
                write(out, Array.get(value, i), depth + 1);
            }
            out.append(']');
        } else {
            throw new IllegalArgumentException(
                    "data cannot hold a value of type " + value.getClass().getName());
        }
    }

    private static void string(StringBuilder out, String s) {
        out.append('"');
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            switch (c) {
                case '"': out.append("\\\""); break;
                case '\\': out.append("\\\\"); break;
                case '\n': out.append("\\n"); break;
                case '\r': out.append("\\r"); break;
                case '\t': out.append("\\t"); break;
                default:
                    if (c < 0x20) {
                        out.append(String.format("\\u%04x", (int) c));
                    } else {
                        out.append(c);
                    }
            }
        }
        out.append('"');
    }

    /** Objects as {@code Map}, arrays as {@code List}, numbers as {@code Long} or {@code Double}. */
    static Object parse(String text) {
        Reader reader = new Reader(text);
        Object value = reader.value();
        reader.space();
        if (reader.at < text.length()) {
            throw reader.error();
        }
        return value;
    }

    private static final class Reader {
        private final String s;
        private int at;

        Reader(String s) {
            this.s = s;
        }

        Object value() {
            space();
            if (at >= s.length()) {
                throw error();
            }
            char c = s.charAt(at);
            switch (c) {
                case '{': return object();
                case '[': return array();
                case '"': return string();
                case 't': return word("true", Boolean.TRUE);
                case 'f': return word("false", Boolean.FALSE);
                case 'n': return word("null", null);
                default: return number();
            }
        }

        private Map<String, Object> object() {
            Map<String, Object> map = new LinkedHashMap<>();
            at++;
            space();
            if (peek('}')) {
                at++;
                return map;
            }
            while (true) {
                space();
                String key = string();
                space();
                expect(':');
                map.put(key, value());
                space();
                if (peek(',')) {
                    at++;
                } else {
                    expect('}');
                    return map;
                }
            }
        }

        private List<Object> array() {
            List<Object> list = new ArrayList<>();
            at++;
            space();
            if (peek(']')) {
                at++;
                return list;
            }
            while (true) {
                list.add(value());
                space();
                if (peek(',')) {
                    at++;
                } else {
                    expect(']');
                    return list;
                }
            }
        }

        private String string() {
            expect('"');
            StringBuilder out = new StringBuilder();
            while (at < s.length()) {
                char c = s.charAt(at++);
                if (c == '"') {
                    return out.toString();
                }
                if (c != '\\') {
                    out.append(c);
                    continue;
                }
                if (at >= s.length()) {
                    break;
                }
                char e = s.charAt(at++);
                switch (e) {
                    case 'b': out.append('\b'); break;
                    case 'f': out.append('\f'); break;
                    case 'n': out.append('\n'); break;
                    case 'r': out.append('\r'); break;
                    case 't': out.append('\t'); break;
                    case 'u':
                        if (at + 4 > s.length()) {
                            throw error();
                        }
                        out.append((char) Integer.parseInt(s.substring(at, at + 4), 16));
                        at += 4;
                        break;
                    default: out.append(e);
                }
            }
            throw error();
        }

        private Object number() {
            int start = at;
            boolean fraction = false;
            while (at < s.length() && "+-0123456789.eE".indexOf(s.charAt(at)) >= 0) {
                char c = s.charAt(at++);
                fraction |= c == '.' || c == 'e' || c == 'E';
            }
            if (start == at) {
                throw error();
            }
            String digits = s.substring(start, at);
            if (!fraction) {
                try {
                    return Long.parseLong(digits);
                } catch (NumberFormatException e) {
                    // Beyond 64 bits: fall through to a double.
                }
            }
            return Double.parseDouble(digits);
        }

        private Object word(String word, Object value) {
            if (!s.startsWith(word, at)) {
                throw error();
            }
            at += word.length();
            return value;
        }

        private boolean peek(char c) {
            return at < s.length() && s.charAt(at) == c;
        }

        private void expect(char c) {
            if (!peek(c)) {
                throw error();
            }
            at++;
        }

        void space() {
            while (at < s.length() && Character.isWhitespace(s.charAt(at))) {
                at++;
            }
        }

        IllegalStateException error() {
            return new IllegalStateException("bad JSON from the native library at " + at);
        }
    }
}
