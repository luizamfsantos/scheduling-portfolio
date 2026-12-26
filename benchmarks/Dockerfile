# The solvers that could run on a server, for measuring on one CPU.
# Build from the repository root: docker build -f benchmarks/Dockerfile -t scheduling-bench .
FROM rust:1-trixie AS build
RUN apt-get update && apt-get install -y cmake libclang-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY data data
RUN cargo build --release --locked -p scheduling-solvers --features highs --example solve \
    && cargo build --release --locked -p scheduling-cp --example pumpkin

FROM python:3.13-slim-trixie
COPY --from=build /src/target/release/examples/solve /usr/local/bin/solve
COPY --from=build /src/target/release/examples/pumpkin /usr/local/bin/pumpkin
ENV SOLVE_BIN=/usr/local/bin/solve PUMPKIN_BIN=/usr/local/bin/pumpkin PYTHONDONTWRITEBYTECODE=1
WORKDIR /work
