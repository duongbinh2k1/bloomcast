# bloomcast-server. Build from the repository root:
#   docker build -f docker/server.Dockerfile -t bloomcast-server .
FROM rust:1.100-slim-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p bloomcast-server

FROM debian:bookworm-slim
# Fonts for the in-process Typst backend (engine=typst), metric-compatible
# with Office: Carlito ≈ Calibri, Caladea ≈ Cambria, Liberation ≈ Times New
# Roman/Arial/Courier New; DejaVu as a fallback with Vietnamese coverage.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        fonts-crosextra-carlito fonts-crosextra-caladea fonts-liberation2 fonts-dejavu-core \
    && rm -rf /var/lib/apt/lists/*
RUN useradd --system --uid 10001 bloomcast \
    && mkdir -p /var/lib/bloomcast/templates \
    && chown bloomcast /var/lib/bloomcast/templates
COPY --from=build /src/target/release/bloomcast-server /usr/local/bin/bloomcast-server
USER bloomcast
ENV BLOOMCAST_ADDR=0.0.0.0:8080 \
    BLOOMCAST_FONT_DIR=/usr/share/fonts/truetype \
    BLOOMCAST_TEMPLATE_DIR=/var/lib/bloomcast/templates
# Stored templates (/v1/templates) outlive the container.
VOLUME /var/lib/bloomcast/templates
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/bloomcast-server"]
