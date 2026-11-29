# Giai đoạn 1: Biên dịch code (Dùng bản mới nhất để hỗ trợ edition 2024)
FROM rust:slim-bookworm AS builder
WORKDIR /app
COPY . .

# Chỉ biên dịch gói server (tự động kéo theo shared)
RUN cargo build --release --package server

# Giai đoạn 2: Đóng gói file chạy siêu nhẹ
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /app

# Chép file binary server đã biên dịch
COPY --from=builder /app/target/release/server /app/server

# Chép thư mục chứa giao diện web tĩnh (HTML/JS/WASM) của client nếu server của bạn phục vụ nó
# LƯU Ý: Kiểm tra xem thư mục chứa web tĩnh của bạn tên là gì (ví dụ: client/dist, static, public...) và sửa lại dòng dưới cho khớp:
COPY --from=builder /app/client /app/client

CMD ["/app/server"]

