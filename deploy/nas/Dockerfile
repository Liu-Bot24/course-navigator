FROM debian:trixie@sha256:2dc419c6d7fe3dad0a2f9fd469c34cc90b0f9ba642d8fde837fe3d7d34a0e7f1 AS runtime
RUN apt-get -o Acquire::Retries=2 update && apt-get install -y --no-install-recommends ca-certificates ffmpeg openssl curl && rm -rf /var/lib/apt/lists/*
ADD --chmod=755 --checksum=sha256:85ded23b9fabe8c1644fc40a8d2bbdd71157affcbd807359c618cc717ee24d7d https://github.com/quickjs-ng/quickjs/releases/download/v0.18.0/qjs-linux-x86_64 /usr/local/bin/qjs

FROM rust:1.96.0-slim-bookworm AS build-tools
RUN sed -i 's|http://deb.debian.org|https://deb.debian.org|g' /etc/apt/sources.list.d/debian.sources && apt-get -o Acquire::Retries=2 update && apt-get install --no-install-recommends -y pkg-config libssl-dev ca-certificates curl unzip && rm -rf /var/lib/apt/lists/*

# A local build context can supply the same archive. Verify both paths below.
FROM scratch AS yt-dlp-archive
ADD https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp_linux.zip /yt-dlp_linux.zip

# The single-file executable unpacks libraries to /tmp at startup. Bundle
# them in the read-only image instead so /tmp can stay noexec.
FROM build-tools AS extractor
COPY --from=yt-dlp-archive /yt-dlp_linux.zip /tmp/yt-dlp.zip
RUN echo '37490532c844b62736f0625b355ef7af7f9006ffc7a7fcb51a4a0edd07294367  /tmp/yt-dlp.zip' | sha256sum -c - \
    && unzip -q /tmp/yt-dlp.zip -d /opt/yt-dlp \
    && test -x /opt/yt-dlp/yt-dlp_linux \
    && test -s /opt/yt-dlp/_internal/yt_dlp_ejs/yt/solver/core.min.js

FROM build-tools AS build
WORKDIR /src
COPY rust rust
RUN --mount=type=cache,id=cn-registry-v1,target=/usr/local/cargo/registry --mount=type=cache,id=cn-target-v1,target=/src/rust/target cargo build -j 4 --manifest-path rust/Cargo.toml --locked --release -p navigator-server --no-default-features --features nas && cp rust/target/release/navigator-server /tmp/

FROM runtime
COPY --from=extractor /opt/yt-dlp/ /opt/yt-dlp/
RUN ln -s /opt/yt-dlp/yt-dlp_linux /usr/local/bin/yt-dlp && yt-dlp --ignore-config --version && qjs -e 'console.log(21*2)' && ffmpeg -version >/dev/null
COPY --from=build /tmp/navigator-server /usr/local/bin/course-navigator
COPY frontend/dist/ /app/web/
COPY deploy/nas/init.sh deploy/nas/renew.sh /app/
ENV HOME=/tmp XDG_CACHE_HOME=/tmp/.cache
WORKDIR /app
ENTRYPOINT ["/usr/local/bin/course-navigator","--host","0.0.0.0","--port","15173","--data","/private","--env","/private/settings.env","--dist","/app/web","--center-share","/share"]
