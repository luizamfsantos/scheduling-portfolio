# The API for Cloud Run. Build from the repository root:
# docker build -f crates/api/Dockerfile -t scheduling-api .
FROM rust:1-trixie AS build
RUN apt-get update && apt-get install -y cmake libclang-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY data data
RUN cargo build --release --locked -p scheduling-api

FROM debian:trixie-slim
COPY --from=build /src/target/release/scheduling-api /usr/local/bin/scheduling-api
USER nobody
ENV PORT=8080
EXPOSE 8080
CMD ["scheduling-api"]
