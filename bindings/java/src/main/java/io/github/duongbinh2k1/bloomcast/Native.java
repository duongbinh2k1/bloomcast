package io.github.duongbinh2k1.bloomcast;

/** The JNI functions of {@code bindings/java/src/lib.rs}. Ids name native engines and templates. */
final class Native {
    static {
        NativeLoader.load();
    }

    private Native() {}

    static native String version();

    static native long engineNew(
            String locale, boolean strict, boolean stripComments, String open, String close);

    static native long compile(long engine, byte[] template);

    static native String lintTemplate(long engine, byte[] template);

    static native void release(long id);

    static native byte[] render(long template, byte[] dataJson);

    static native Object[] renderWithReport(long template, byte[] dataJson);

    static native String lintData(long template, byte[] dataJson);

    static native String schema(long template);

    static native String format(long template);
}
