FROM debian:trixie@sha256:2dc419c6d7fe3dad0a2f9fd469c34cc90b0f9ba642d8fde837fe3d7d34a0e7f1 AS runtime
RUN apt-get -o Acquire::Retries=2 update && apt-get install -y --no-install-recommends ca-certificates ffmpeg openssl curl && rm -rf /var/lib/apt/lists/*
ADD --chmod=755 --checksum=sha256:57fb976d662123be366065e364f0f4a8924007c2988c7b1ca3b309201333cc7a https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp_linux /usr/local/bin/yt-dlp
ADD --chmod=755 --checksum=sha256:85ded23b9fabe8c1644fc40a8d2bbdd71157affcbd807359c618cc717ee24d7d https://github.com/quickjs-ng/quickjs/releases/download/v0.18.0/qjs-linux-x86_64 /usr/local/bin/qjs
RUN yt-dlp --ignore-config --version && qjs -e 'console.log(21*2)' && ffmpeg -version | head -1

FROM rust:1.96.0-slim-bookworm AS build
RUN sed -i 's|http://deb.debian.org|https://deb.debian.org|g' /etc/apt/sources.list.d/debian.sources && apt-get -o Acquire::Retries=2 update && apt-get install --no-install-recommends -y pkg-config libssl-dev ca-certificates curl unzip && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY rust rust
RUN --mount=type=cache,id=cn-registry-v1,target=/usr/local/cargo/registry --mount=type=cache,id=cn-target-v1,target=/src/rust/target cargo build -j 4 --manifest-path rust/Cargo.toml --locked --release -p navigator-server --no-default-features --features nas && cp rust/target/release/navigator-server /tmp/

FROM runtime
COPY --from=build /tmp/navigator-server /usr/local/bin/course-navigator
COPY frontend/dist/ /app/web/
COPY deploy/nas/init.sh deploy/nas/renew.sh /app/
ENV HOME=/tmp XDG_CACHE_HOME=/tmp/.cache
WORKDIR /app
ENTRYPOINT ["/usr/local/bin/course-navigator","--host","0.0.0.0","--port","15173","--data","/private","--env","/private/settings.env","--dist","/app/web","--center-share","/share"]
