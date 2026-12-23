FROM rust:trixie AS builder
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY src ./src
ARG CARGO_BUILD_JOBS=4
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/build/target \
    cargo build --locked --release && cp target/release/mcp-web-search /server

# Keep only the stripped binary, dynamic loader and linked libraries.
# rustls embeds the trusted roots, so no system certificate bundle is needed.
RUN mkdir -p /runtime/app && strip -o /runtime/app/server /server && \
    ldd /server | awk '{ for (i=1; i<=NF; i++) if ($i ~ /^\//) print $i }' | \
    xargs -r cp -L --parents -t /runtime

FROM scratch
COPY --from=builder /runtime/ /
WORKDIR /app
USER 65532:65532
EXPOSE 8765
CMD ["./server"]
