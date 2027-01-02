package io.github.duongbinh2k1.bloomcast;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotSame;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.math.BigDecimal;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.time.LocalDate;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Base64;
import java.util.Collections;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import org.junit.jupiter.api.Test;

/**
 * Runs against the native library named by {@code -Dbloomcast.library.path} or packed in the jar;
 * fixtures come from the repository's {@code fixtures/} ({@code -Dbloomcast.fixtures} overrides).
 */
class BloomcastTest {
    private static final Path FIXTURES =
            Paths.get(System.getProperty("bloomcast.fixtures", "../../fixtures"));

    private static byte[] fixture(String name, String file) {
        try {
            return Files.readAllBytes(FIXTURES.resolve(name).resolve(file));
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }

    private static byte[] template(String name) {
        return fixture(name, "template.docx");
    }

    private static String data(String name) {
        return new String(fixture(name, "data.json"), StandardCharsets.UTF_8);
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> dataMap(String name) {
        return (Map<String, Object>) Json.parse(data(name));
    }

    private static boolean isZip(byte[] document) {
        return document.length > 2 && document[0] == 'P' && document[1] == 'K';
    }

    @Test
    void versionMatchesThePom() throws IOException {
        String pom = new String(Files.readAllBytes(FIXTURES.resolve("../bindings/java/pom.xml")),
                StandardCharsets.UTF_8);
        String revision = pom.replaceAll("(?s).*<revision>([^<]+)</revision>.*", "$1");
        assertEquals(revision, Bloomcast.version());
    }

    @Test
    void renderingAFixtureTwiceGivesTheSameBytes() {
        try (Engine engine = Engine.builder().strict(true).build();
                Template template = engine.compile(template("formatters-vi"))) {
            byte[] docx = template.render(data("formatters-vi"));
            assertTrue(isZip(docx));
            assertArrayEquals(docx, template.render(data("formatters-vi")));
            assertArrayEquals(docx, template.render(data("formatters-vi").getBytes(StandardCharsets.UTF_8)));
            assertEquals("docx", template.getFormat());
        }
    }

    @Test
    void renderWithReportReturnsWarnings() {
        try (Template template = new Engine().compile(template("formatters-vi"))) {
            RenderReport report = template.renderWithReport("{}");
            assertTrue(isZip(report.getDocument()));
            Diagnostic first = report.getWarnings().get(0);
            assertEquals("W101", first.getCode());
            assertFalse(first.isError());
            assertEquals("word/document.xml", first.getLocation().getPart());
        }
    }

    @Test
    void strictDataErrorsThrow() {
        try (Template template = Engine.builder().strict(true).build().compile(template("formatters-vi"))) {
            BloomcastException e = assertThrows(BloomcastException.class, () -> template.render("{}"));
            assertEquals("E011", e.getCode());
            assertTrue(e.getMessage().contains("E011"), e.getMessage());
        }
    }

    @Test
    void badFilesAndOptions() {
        Engine engine = new Engine();
        assertEquals("E006", assertThrows(BloomcastException.class,
                () -> engine.compile("not a docx".getBytes(StandardCharsets.UTF_8))).getCode());
        Engine unknown = Engine.builder().locale("xx").build();
        assertEquals("E010", assertThrows(BloomcastException.class,
                () -> unknown.compile(template("formatters-vi"))).getCode());
        assertThrows(BloomcastException.class, () -> Engine.builder().delimiters("", "}}").build());
        assertThrows(NullPointerException.class, () -> engine.compile(null));
    }

    @Test
    void templateErrorsCarryLocations() {
        byte[] broken = Fixtures.docxWithBody("<w:p><w:r><w:t>{{#each items}}</w:t></w:r></w:p>");
        LintReport report = new Engine().lint(broken);
        assertFalse(report.isOk());
        Diagnostic error = report.getErrors().get(0);
        assertTrue(error.isError());
        assertEquals("word/document.xml", error.getLocation().getPart());
        assertEquals(1, error.getLocation().getParagraph());
        BloomcastException e = assertThrows(BloomcastException.class, () -> new Engine().compile(broken));
        assertEquals(error.getCode(), e.getCode());
        assertEquals(error.getCode(), e.getDiagnostics().get(0).getCode());

        byte[] source = template("invoice-basic");
        LintReport clean = new Engine().lint(source);
        assertTrue(clean.isOk());
        assertTrue(clean.getErrors().isEmpty());
        try (Template template = new Engine().compile(source)) {
            assertTrue(template.lint().isOk());
            assertTrue(template.lint().getWarnings().isEmpty());
        }
    }

    @Test
    void dataMustBeAJsonObject() {
        try (Template template = new Engine().compile(template("invoice-basic"))) {
            assertTrue(isZip(template.render()));
            assertTrue(isZip(template.render((String) null)));
            assertTrue(isZip(template.render((Map<String, ?>) null)));
            assertThrows(IllegalArgumentException.class, () -> template.render("[]"));
            assertThrows(IllegalArgumentException.class, () -> template.render("{"));
            Map<String, Object> nan = Collections.<String, Object>singletonMap("x", Double.NaN);
            assertThrows(IllegalArgumentException.class, () -> template.render(nan));
            Map<String, Object> odd = Collections.<String, Object>singletonMap("x", new Object());
            assertThrows(IllegalArgumentException.class, () -> template.render(odd));
            Map<String, Object> cycle = new HashMap<>();
            cycle.put("self", cycle);
            assertThrows(IllegalArgumentException.class, () -> template.render(cycle));
        }
    }

    @Test
    void javaValuesRenderLikeTheirJsonForm() {
        try (Template template = Engine.builder().strict(true).build().compile(template("formatters-vi"))) {
            byte[] expected = template.render(data("formatters-vi"));
            assertArrayEquals(expected, template.render(dataMap("formatters-vi")));
            Map<String, Object> typed = new LinkedHashMap<>(dataMap("formatters-vi"));
            typed.put("amount", new BigDecimal("51500000"));
            typed.put("amount_usd", new BigDecimal("2025.50"));
            typed.put("signed_on", LocalDate.of(2026, 12, 5));
            assertArrayEquals(expected, template.render(typed));
        }
    }

    @Test
    @SuppressWarnings("unchecked")
    void imageBytesAreSentAsBase64() {
        try (Template template = Engine.builder().strict(true).build().compile(template("images"))) {
            byte[] expected = template.render(data("images"));
            Map<String, Object> raw = dataMap("images");
            for (String key : Arrays.asList("logo", "signature")) {
                Map<String, Object> image = new LinkedHashMap<>((Map<String, Object>) raw.get(key));
                String text = (String) image.get("data");
                image.put("data", Base64.getDecoder().decode(text.substring(text.indexOf(',') + 1)));
                raw.put(key, image);
            }
            assertArrayEquals(expected, template.render(raw));
        }
    }

    @Test
    @SuppressWarnings("unchecked")
    void schemaAndDataChecks() {
        try (Template template = new Engine().compile(template("invoice-basic"))) {
            Map<String, Object> schema = (Map<String, Object>) Json.parse(template.schema());
            assertEquals("object", schema.get("type"));
            assertTrue(((List<Object>) schema.get("required")).contains("items"));
            assertTrue(template.lint(data("invoice-basic")).getWarnings().isEmpty());
            LintReport report = template.lint("{\"items\": [{}]}");
            assertTrue(report.isOk());
            assertTrue(report.getWarnings().stream()
                    .anyMatch(w -> w.getCode().equals("W101") && w.getMessage().startsWith("/items/0/")));
        }
        try (Template strict = Engine.builder().strict(true).build().compile(template("invoice-basic"))) {
            assertFalse(strict.lint("{}").isOk());
            assertFalse(strict.lint(new HashMap<String, Object>()).isOk());
        }
    }

    @Test
    void spreadsheetsAndPresentationsKeepTheirFormat() {
        try (Engine engine = new Engine();
                Template sheet = engine.compile(fixture("spreadsheet-report", "template.xlsx"));
                Template deck = engine.compile(fixture("presentation-slides", "template.pptx"))) {
            assertEquals("xlsx", sheet.getFormat());
            assertEquals("pptx", deck.getFormat());
            assertTrue(isZip(sheet.render(data("spreadsheet-report"))));
            assertTrue(isZip(deck.render(data("presentation-slides"))));
        }
    }

    @Test
    void closedHandlesThrowAndCloseIsIdempotent() {
        Engine engine = new Engine();
        Template template = engine.compile(template("invoice-basic"));
        engine.close();
        engine.close();
        // A template outlives its engine.
        assertTrue(isZip(template.render(data("invoice-basic"))));
        assertThrows(IllegalStateException.class, () -> engine.compile(template("invoice-basic")));
        template.close();
        template.close();
        assertThrows(IllegalStateException.class, template::render);
    }

    /** An application server can hold a second copy of the library in the thread's class loader. */
    @Test
    void exceptionsComeFromTheCallersClassLoader() throws Exception {
        URL classes = BloomcastException.class.getProtectionDomain().getCodeSource().getLocation();
        Thread thread = Thread.currentThread();
        ClassLoader before = thread.getContextClassLoader();
        try (URLClassLoader other = new URLClassLoader(new URL[] {classes}, null);
                Engine engine = new Engine()) {
            assertNotSame(BloomcastException.class, other.loadClass(BloomcastException.class.getName()));
            thread.setContextClassLoader(other);
            assertThrows(BloomcastException.class, () -> engine.compile(new byte[] {1, 2, 3}));
        } finally {
            thread.setContextClassLoader(before);
        }
    }

    @Test
    void renderingFromThreadsGivesTheSameBytes() throws Exception {
        ExecutorService pool = Executors.newFixedThreadPool(8);
        try (Template template = new Engine().compile(template("large-table"))) {
            String source = data("large-table");
            byte[] expected = template.render(source);
            List<Future<byte[]>> results = new ArrayList<>();
            for (int i = 0; i < 32; i++) {
                results.add(pool.submit(() -> template.render(source)));
            }
            for (Future<byte[]> result : results) {
                assertArrayEquals(expected, result.get());
            }
        } finally {
            pool.shutdown();
        }
    }

    @Test
    void unreachableTemplatesAreReleased() throws Exception {
        Engine engine = new Engine();
        byte[] source = template("invoice-basic");
        for (int i = 0; i < 200; i++) {
            engine.compile(source);
        }
        // Nothing to assert directly; collecting must not crash the reaper or the JVM.
        System.gc();
        Thread.sleep(100);
        try (Template template = engine.compile(source)) {
            assertTrue(isZip(template.render(data("invoice-basic"))));
        }
    }

    @Test
    void jsonReaderHandlesEscapesAndNumbers() {
        @SuppressWarnings("unchecked")
        Map<String, Object> map = (Map<String, Object>) Json.parse(
                "{\"a\": \"x\\\"\\u00e9\\n\", \"b\": [1, -2.5e3, true, null], \"c\": {}}");
        assertEquals("x\"é\n", map.get("a"));
        assertEquals(Arrays.asList(1L, -2500.0, true, null), map.get("b"));
        assertEquals(Collections.emptyMap(), map.get("c"));
        assertNull(Json.data(null));
    }
}
