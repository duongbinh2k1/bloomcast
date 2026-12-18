# Bloomcast for Java

Fill JSON data into Word, Excel and PowerPoint templates (DOCX, XLSX, PPTX), keeping their formatting. A JNI binding to [Bloomcast](https://github.com/duongbinh2k1/bloomcast), written in Rust: Java 8 or later, no dependencies, one jar carrying the native library for Linux x86_64/aarch64 (glibc 2.17+), macOS x86_64/aarch64 and Windows x86_64.

## Install

The jar is attached to each [GitHub release](https://github.com/duongbinh2k1/bloomcast/releases) (not on Maven Central yet). Put it in your local Maven repository:

```sh
mvn install:install-file -Dfile=bloomcast-0.1.0-alpha.6.jar \
  -DgroupId=io.github.duongbinh2k1 -DartifactId=bloomcast -Dversion=0.1.0-alpha.6 -Dpackaging=jar
```

```xml
<dependency>
  <groupId>io.github.duongbinh2k1</groupId>
  <artifactId>bloomcast</artifactId>
  <version>0.1.0-alpha.6</version>
</dependency>
```

## Use

```java
import io.github.duongbinh2k1.bloomcast.*;

try (Engine engine = Engine.builder().locale("en-US").build();
     Template tpl = engine.compile(Files.readAllBytes(Paths.get("invoice.docx")))) {   // compile once
    byte[] docx = tpl.render("{\"customer\": {\"name\": \"Lan Pham\"}, \"items\": []}");  // render many times
    Files.write(Paths.get("out.docx"), docx);
}
```

Data is JSON text, UTF-8 bytes or a `Map<String, ?>`. `Engine` and `Template` are thread-safe; keep a compiled template as a singleton (a Spring bean) and render from any number of threads. Errors throw `BloomcastException` with `getCode()` and `getDiagnostics()`. The full API, Spring Boot setup and performance notes are in the [API guide](https://duongbinh2k1.github.io/bloomcast/en/guide/api#java).

## Build from source

```sh
cargo build -p bloomcast-java && sh bindings/java/copy-native.sh debug
cd bindings/java && mvn test        # or mvn package for the jar
```

`mvn package` packs every library found under `native/<os>-<arch>/`; `-Dbloomcast.library.path=FILE` loads a library from elsewhere.

Pre-release: the API may still change before 0.1.0. Apache-2.0.
