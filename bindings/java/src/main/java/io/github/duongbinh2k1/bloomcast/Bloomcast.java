package io.github.duongbinh2k1.bloomcast;

/** Entry point: {@code Bloomcast.version()}; templates are compiled by an {@link Engine}. */
public final class Bloomcast {
    private Bloomcast() {}

    /** The version of the native library, e.g. {@code 0.1.0-alpha.4}. */
    public static String version() {
        return Native.version();
    }
}
