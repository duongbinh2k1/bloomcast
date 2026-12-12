# docgen-server. Build from the repository root:
#   docker build -f docker/server.Dockerfile -t docgen-server .
FROM rust:1.100-slim-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p docgen-server

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 docgen
COPY --from=build /src/target/release/docgen-server /usr/local/bin/docgen-server
USER docgen
ENV DOCGEN_ADDR=0.0.0.0:8080
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/docgen-server"]
