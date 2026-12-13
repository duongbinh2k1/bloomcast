# Gotenberg with metric-compatible fonts for Office documents, so PDFs keep
# the template's line breaks and page breaks:
#   Calibri → Carlito, Cambria → Caladea, Times New Roman/Arial/Courier New →
#   Liberation, plus Noto for Vietnamese and other scripts.
FROM gotenberg/gotenberg:9
USER root
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        fonts-crosextra-carlito fonts-crosextra-caladea fonts-liberation2 fonts-noto-core \
    && rm -rf /var/lib/apt/lists/* \
    && fc-cache -f
USER gotenberg
