# docgen-server. Build from the repository root:
#   docker build -f docker/server.Dockerfile -t docgen-server .
FROM rust:1.100-slim-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p docgen-server

FROM debian:bookworm-slim
# Fonts for the in-process Typst backend (engine=typst), metric-compatible
# with Office: Carlito ≈ Calibri, Caladea ≈ Cambria, Liberation ≈ Times New
# Roman/Arial/Courier New; DejaVu as a fallback with Vietnamese coverage.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        fonts-crosextra-carlito fonts-crosextra-caladea fonts-liberation2 fonts-dejavu-core \
    && rm -rf /var/lib/apt/lists/*
RUN useradd --system --uid 10001 docgen \
    && mkdir -p /var/lib/docgen/templates \
    && chown docgen /var/lib/docgen/templates
COPY --from=build /src/target/release/docgen-server /usr/local/bin/docgen-server
USER docgen
ENV DOCGEN_ADDR=0.0.0.0:8080 \
    DOCGEN_FONT_DIR=/usr/share/fonts/truetype \
    DOCGEN_TEMPLATE_DIR=/var/lib/docgen/templates
# Stored templates (/v1/templates) outlive the container.
VOLUME /var/lib/docgen/templates
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/docgen-server"]
