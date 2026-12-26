# Goby Server: one program, one volume (/data), one port (8080). See README.md.
# Built from the repository's root, since the server is made with the Rust core (core/):
#   docker build -f apps/server/Dockerfile -t goby-server:dev .
FROM rust:1-alpine AS build
# The repository's layout, so the server finds the core where it does in a checkout.
WORKDIR /goby
COPY core ./core
COPY apps/server ./apps/server
RUN cd apps/server && cargo build --release --locked --bin goby-server && cp target/release/goby-server /goby-server

# The program by itself, which runs on any Linux (scripts/package.sh).
FROM scratch AS program
COPY --from=build /goby-server /goby-server

FROM alpine:3
ENV GOBY_DATA=/data PORT=8080
COPY --from=build /goby-server /usr/local/bin/goby-server
# User 1000, as the Node image had: whose files existing volumes have.
RUN adduser -D -u 1000 goby && mkdir -p /data && chown goby:goby /data
USER goby
VOLUME /data
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s CMD wget -qO /dev/null http://127.0.0.1:8080/api/info || exit 1
ENTRYPOINT ["goby-server"]
CMD ["serve"]
