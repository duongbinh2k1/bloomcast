package io.github.duongbinh2k1.bloomcast;

import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.Locale;

/**
 * Loads the native library: the file named by the system property {@code bloomcast.library.path}
 * if set, else the copy for this platform packed in the jar (extracted to a temporary file, as
 * JNI cannot load from inside a jar), else {@code bloomcast_java} from {@code java.library.path}.
 */
final class NativeLoader {
    static final String PROPERTY = "bloomcast.library.path";
    private static final String RESOURCES = "/io/github/duongbinh2k1/bloomcast/native/";

    private NativeLoader() {}

    static synchronized void load() {
        String path = System.getProperty(PROPERTY);
        if (path != null && !path.isEmpty()) {
            System.load(new File(path).getAbsolutePath());
            return;
        }
        String name = System.mapLibraryName("bloomcast_java");
        String resource = RESOURCES + platform() + "/" + name;
        try (InputStream in = NativeLoader.class.getResourceAsStream(resource)) {
            if (in == null) {
                System.loadLibrary("bloomcast_java");
                return;
            }
            Path file = Files.createTempFile("bloomcast-", "-" + name);
            file.toFile().deleteOnExit();
            Files.copy(in, file, StandardCopyOption.REPLACE_EXISTING);
            System.load(file.toAbsolutePath().toString());
        } catch (IOException e) {
            throw new UnsatisfiedLinkError("cannot extract " + resource + ": " + e);
        }
    }

    /** {@code linux-x86_64}, {@code macos-aarch64}, {@code windows-x86_64}… */
    static String platform() {
        String os = System.getProperty("os.name", "").toLowerCase(Locale.ROOT);
        String arch = System.getProperty("os.arch", "").toLowerCase(Locale.ROOT);
        String system;
        if (os.startsWith("linux")) {
            system = "linux";
        } else if (os.startsWith("mac") || os.startsWith("darwin")) {
            system = "macos";
        } else if (os.startsWith("windows")) {
            system = "windows";
        } else {
            system = os.replaceAll("\\W", "");
        }
        String machine;
        if (arch.equals("amd64") || arch.equals("x86_64")) {
            machine = "x86_64";
        } else if (arch.equals("aarch64") || arch.equals("arm64")) {
            machine = "aarch64";
        } else {
            machine = arch;
        }
        return system + "-" + machine;
    }
}
