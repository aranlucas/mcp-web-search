FROM rust:trixie AS builder
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
# Compile dependencies against an empty main, so source edits reuse this layer.
RUN mkdir src && echo 'fn main() {}' > src/main.rs && cargo build --locked --release
COPY src ./src
# The checkout can be older than the empty main's build, which Cargo would call fresh.
RUN touch src/main.rs && cargo build --locked --release && cp target/release/mcp-web-search /server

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
