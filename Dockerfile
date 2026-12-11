FROM rust:1.97-bookworm AS build

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
       pkg-config libxkbcommon-dev libwayland-dev libgl1-mesa-dev \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY Cargo.toml Cargo.lock README.md ./
COPY src ./src
COPY tests ./tests

RUN cargo test --locked
RUN cargo build --locked --release

FROM scratch AS export
COPY --from=build /app/target/release/ap51flash-gui /ap51flash-gui
COPY --from=build /app/README.md /README.md
