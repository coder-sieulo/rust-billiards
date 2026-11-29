# Triển khai Discord Activity bằng tay

Bạn cần có một ứng dụng trong Discord Developer Portal, một kênh thoại để thử và quyền quản lý ứng dụng đó. Các lệnh dưới đây chạy từ thư mục gốc dự án, trừ khi có chỉ dẫn khác.

## 1. Cấu hình ứng dụng Discord

Trên Discord desktop hoặc web, bật **User Settings → Advanced → Developer Mode** ở tài khoản dùng để mở bản thử. [Bật Developer Mode](https://docs.discord.com/developers/activities/building-an-activity#step-0-enable-developer-mode)

1. Mở [Discord Developer Portal](https://discord.com/developers/applications), chọn **New Application** hoặc mở ứng dụng bạn đã tạo.
2. Trong **OAuth2**, lấy **Client ID** và **Client Secret**. Thêm `https://127.0.0.1` vào **Redirects** theo hướng dẫn của Discord cho luồng Embedded App SDK, rồi lưu.
3. Trong **Bot**, lấy token bot của cùng ứng dụng nếu muốn bật multiplayer. Axum dùng token này để kiểm tra tài khoản có thực sự tham gia phiên Activity trước khi cấp ghế hoặc quyền xem. [Xác thực phiên Activity](https://docs.discord.com/developers/activities/development-guides/multiplayer-experience#preventing-unwanted-activity-sessions)
4. Trong **Activities → Settings**, bật **Enable Activities**. Kiểm tra ứng dụng có Entry Point **Launch** trong mục lệnh. Trong **Installation**, bật ngữ cảnh cài đặt phù hợp với nơi thử nghiệm và dùng liên kết cài đặt của ứng dụng nếu Discord yêu cầu.
5. Để thử trên iOS và Android, bật nền tảng tương ứng trong cài đặt Activity. [Hướng dẫn tạo Activity](https://docs.discord.com/developers/activities/building-an-activity) · [Hỗ trợ di động](https://docs.discord.com/developers/activities/development-guides/mobile)

## 2. Build và chạy bản thử

Cài Rust stable, npm, Trunk và `cloudflared` trước khi chạy.

```bash
rustup target add wasm32-unknown-unknown
cargo install --locked trunk
(cd client && npm ci && trunk build --locked --release)
```

Trong terminal chạy máy chủ, nhập Client Secret và Bot Token mà không hiển thị trên màn hình. Biến môi trường chỉ cần có trong terminal này.

```bash
read -rp 'Discord Client ID: ' DISCORD_CLIENT_ID
read -rsp 'Discord Client Secret: ' DISCORD_CLIENT_SECRET
printf '\n'
read -rsp 'Discord Bot Token (để trống nếu chỉ thử chế độ tập): ' DISCORD_BOT_TOKEN
printf '\n'
export DISCORD_CLIENT_ID DISCORD_CLIENT_SECRET DISCORD_BOT_TOKEN
cargo run --locked --release -p server
```

Mở `http://127.0.0.1:8080/` để thử chế độ tập. Endpoint `/api/config` trả về Client ID và cờ `multiplayer`. Gọi `/health` để kiểm tra máy chủ đang chạy. Axum phục vụ cả bản web trong `client/dist` và các endpoint OAuth. Không đưa Client Secret hoặc Bot Token vào HTML, JavaScript, thư mục `dist` hoặc Git.

## 3. Mở tunnel và gắn URL Mapping

Giữ Axum chạy và mở terminal thứ hai.

```bash
cloudflared tunnel --url http://127.0.0.1:8080
```

1. Lấy hostname HTTPS mà tunnel in ra. Mở URL trên trình duyệt để xác nhận tải được bàn bida.
2. Trong Developer Portal, mở **Activities → URL Mappings**. Thêm prefix `/` và target là hostname của tunnel, ví dụ `pool-example.trycloudflare.com`. Giữ tunnel chạy trong suốt buổi thử. Nếu khởi động lại và hostname đổi, cập nhật mapping.
3. Với avatar người dùng, thêm mapping `/discord-cdn` trỏ về `cdn.discordapp.com`. Tài nguyên avatar sẽ đi qua proxy Discord cùng Activity. [URL Mapping và tài nguyên bên ngoài](https://docs.discord.com/developers/activities/development-guides/networking)

### Thử trực tiếp bằng Application URL Override

Discord desktop và web cho phép trỏ Activity tới một địa chỉ phát triển qua **Application URL Override**. Dùng địa chỉ localhost có HTTPS nếu thử trên chính máy chạy server. Axum trong dự án nghe HTTP mặc định, vì vậy cần thêm reverse proxy HTTPS cục bộ nếu dùng cách này. Khi dùng override, Discord không xử lý URL Mapping, nên ảnh avatar qua `/discord-cdn` cần proxy cục bộ tương ứng. Dùng tunnel và tắt override khi thử trên nhiều thiết bị hoặc kiểm tra cấu hình proxy giống bản triển khai. [Phát triển Activity ở localhost](https://docs.discord.com/developers/activities/development-guides/local-development)

## 4. Mở trong kênh thoại và kiểm tra

1. Vào kênh thoại Discord bằng tài khoản có quyền sử dụng ứng dụng thử nghiệm. Mở **App Launcher**, tìm ứng dụng và bấm **Launch**.
2. Chấp thuận yêu cầu OAuth của Discord nếu được hỏi. Kiểm tra tên và avatar hiển thị, rồi thử ngắm, kéo thanh lực rồi thả để đánh.
3. Chọn **Tạo phòng**, rồi gửi mã cho tài khoản thứ hai. Bạn đó mở **cùng phiên** Activity, nhập mã và chọn **Vào phòng**. Cả hai bấm **Sẵn sàng** để bắt đầu. Thử phá bi, chuyển lượt và đặt bi cái. Mời tài khoản thứ ba vào xem và kiểm tra cả ba nhận cùng trạng thái. Ngắt kết nối một người chơi rồi vào lại trong 30 giây để kiểm tra khôi phục ghế.
4. Thu nhỏ cửa sổ thoại, sau đó mở Activity trên điện thoại nếu đã bật nền tảng di động. Kiểm tra bàn còn nằm trọn trong màn hình và có thể đặt bi cái bằng cảm ứng sau phạm lỗi.

| Hiện tượng | Kiểm tra |
| --- | --- |
| Trunk báo `invalid value 1 for --no-color` | Chạy lại lệnh build với `env -u NO_COLOR trunk build --locked --release` trong thư mục `client` |
| Không tìm thấy Activity | Kiểm tra Enable Activities, Entry Point Launch và quyền cài ứng dụng của tài khoản thử |
| Trang trắng hoặc lỗi tải WASM | Kiểm tra mapping `/`, tunnel, thư mục `CLIENT_DIST` và phản hồi HTTP của file `.wasm` |
| SDK báo lỗi kết nối | Kiểm tra `/api/config`, Client ID, endpoint `/api/token`, Client Secret và phần Redirects của đúng ứng dụng |
| Có tên nhưng thiếu avatar | Kiểm tra mapping `/discord-cdn` |
| Có tên nhưng không vào phòng | Kiểm tra `DISCORD_BOT_TOKEN`, tất cả đã vào cùng phiên Activity và proxy chuyển tiếp WebSocket `/ws` |

## 5. Đổi từ tunnel sang host ổn định

Build client và server ở cùng một bản mã. Chuyển thư mục `client/dist` và binary `target/release/server` lên host có hệ điều hành tương thích với binary. Đặt `CLIENT_DIST` thành đường dẫn tuyệt đối đến thư mục bản web, cấp các biến Discord bằng hệ thống quản lý bí mật của host và để trình quản lý dịch vụ khởi động lại Axum khi cần. Mặc định Axum nghe `127.0.0.1:8080`. Nếu proxy nằm trong container hoặc máy khác, đặt `BIND_ADDR` phù hợp với kết nối nội bộ.

Đặt reverse proxy HTTPS trước Axum. Nếu dùng Caddy trên cùng host, trỏ DNS của tên miền thật về host, mở cổng 80 và 443, rồi thay `pool.example.com` bằng tên miền của bạn trong Caddyfile. Cấu hình này chuyển tiếp trang web, API và kết nối WebSocket ở `/ws`. [Caddy reverse_proxy](https://caddyserver.com/docs/caddyfile/directives/reverse_proxy)

```caddyfile
pool.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

Xác nhận `https://pool.example.com/health` trả về HTTP 204 với tên miền thật của bạn. Đổi target của URL Mapping `/` sang hostname ổn định, giữ mapping avatar và lặp lại phần kiểm tra WSS trong kênh thoại.

Giữ binary và thư mục bản web của phiên bản trước theo cặp. Nếu bản mới gặp lỗi, khôi phục cả hai, khởi động lại Axum và thử lại từ App Launcher.
