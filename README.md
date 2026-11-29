# Kế hoạch triển khai game bida 8 bóng trên Discord

Trong 24 ngày, xây dựng một Discord Activity cho phép tập đánh bida một mình trên trình duyệt và chơi đối kháng hai người trong cùng một phiên Activity. Người vào sau có thể xem ván đang diễn ra. Bản bàn giao gồm bản web Bevy/WebAssembly, máy chủ Axum và quy trình triển khai để kiểm thử trong Discord.

| Giai đoạn | Thời gian | Đầu ra |
| --- | --- | --- |
| Môi trường và khung dự án | Ngày 1–2 | Canvas Bevy chạy trên web, đăng nhập Discord thành công |
| Vật lý và bàn bida | Ngày 3–7 | Bàn 16 bi, điều khiển chuột và cảm ứng, chơi thử trong Discord |
| Luật 8 bóng | Ngày 8–11 | Một ván có lượt, nhóm bi, phạm lỗi và kết quả |
| Multiplayer | Ngày 12–18 | Hai người chơi và người xem nhận cùng trạng thái ván từ máy chủ |
| Giao diện, âm thanh và triển khai | Ngày 19–24 | Bản triển khai HTTPS/WSS đã kiểm thử trên Discord desktop và điện thoại |

## Giai đoạn 1 · Môi trường và khung dự án

**Ngày 1–2**

1. Cài Rust stable, Cargo, Node.js/npm để đóng gói SDK JavaScript, và Trunk để build bản web. Khi tạo khung, thử build sớm để chốt bộ phiên bản Bevy và `bevy_rapier2d` tương thích với WebAssembly. Lưu `Cargo.lock` và lockfile npm để tái lập bản build. [Trunk](https://github.com/trunk-rs/trunk)
2. Tạo Cargo workspace và ba crate. Chạy một scene Bevy tối thiểu trong Chrome hoặc Firefox trước khi tích hợp Discord.
3. Tạo ứng dụng trong Discord Developer Portal, bật Activities, cấu hình OAuth2 và URL Mapping theo hướng dẫn chính thức. Đưa Client ID vào cấu hình web và giữ Client Secret trong biến môi trường của Axum. [Discord Developer Portal](https://discord.com/developers) · [Hướng dẫn tạo Activity](https://docs.discord.com/developers/activities/building-an-activity)
4. Thêm `index.html` và `discord-bridge.js`. Bundle `@discord/embedded-app-sdk` bằng công cụ JavaScript, rồi để Trunk đưa bundle vào bản build cùng WASM. Bridge đợi `ready()`, gọi `authorize`, gửi mã đến `POST /api/token` để Axum đổi mã, rồi gọi `authenticate`. Qua `wasm-bindgen`, truyền hồ sơ hiển thị gồm ID, tên, avatar và ngữ cảnh Activity sang Bevy. Dùng chế độ khách khi mở trang trực tiếp để tiện phát triển offline. [Discord Embedded App SDK](https://github.com/discord/embedded-app-sdk) · [Luồng xác thực Activity](https://docs.discord.com/developers/activities/building-an-activity)

```bash
rustup target add wasm32-unknown-unknown
cargo install --locked trunk
# Sau khi tạo client/index.html, chạy trong thư mục client
trunk serve
```

```text
.
├── Cargo.toml
├── client/              # Bevy/WASM, input, đồ họa và cầu nối Discord
│   ├── index.html
│   ├── discord-bridge.js
│   └── src/
├── server/              # Axum/Tokio, OAuth, phòng chơi và mô phỏng online
│   └── src/
└── shared/              # Kiểu dữ liệu, giao thức và luật ván dùng chung
    └── src/
```

**Nghiệm thu.** Canvas tải trên trình duyệt thường. Bản thử trong Discord hoàn tất xác thực và hiển thị tên, avatar trong Bevy. Kiểm tra bản build web để xác nhận Client Secret chỉ có ở backend.

## Giai đoạn 2 · Vật lý và bàn bida

**Ngày 3–7**

- **Ngày 3–4.** Dựng mặt bàn, bốn cạnh băng chia thành các đoạn collider để chừa miệng lỗ và sáu sensor ở bốn góc, hai giữa cạnh dài. Tạo một bi cái và 15 bi mục tiêu xếp tam giác. Chốt đơn vị tọa độ, bán kính, khối lượng, độ nảy và linear damping. Dùng bước mô phỏng cố định và thử CCD cho bi ở tốc độ cao. Ghi nhận bi vào lỗ một lần và loại bi đó khỏi mô phỏng hiện tại.
- **Ngày 5–6.** Đổi tọa độ chuột và cảm ứng sang tọa độ bàn. Vẽ đường ngắm, hiển thị lực kéo và giới hạn lực đánh. Chỉ nhận cú mới khi mọi bi đã dưới ngưỡng vận tốc trong nhiều bước liên tiếp. Kiểm tra lực nhẹ, cú phá mạnh, va chạm băng và đường bi sát miệng lỗ.
- **Ngày 7.** Dùng `cloudflared` hoặc `ngrok` mở tunnel cho máy chủ thử nghiệm. Cho URL Mapping `/` trỏ về địa chỉ HTTPS của tunnel, phục vụ cả bản web và các tuyến API tương đối qua cùng một đầu vào. Mở Activity trong kênh thoại và thử một lượt đánh. [Hướng dẫn chạy Activity trong Discord](https://docs.discord.com/developers/activities/building-an-activity)

**Nghiệm thu.** Có thể ngắm và đánh bằng cả chuột lẫn cảm ứng. Bi bật băng, giảm tốc và dừng ổn định. Cả sáu lỗ nhận bi, bi không xuyên qua băng hoặc bi khác khi đánh mạnh, và bàn mở được trong Discord.

## Giai đoạn 3 · Luật bida 8 bóng

**Ngày 8–11**

Đặt logic luật trong `shared` để dùng ở chế độ tập và trên máy chủ. Chế độ tập có thể điều khiển cả hai lượt trên cùng thiết bị để kiểm tra một ván đầy đủ. Mỗi cú ghi lại bi mục tiêu đầu tiên chạm bi cái, các bi vào lỗ, việc bi cái vào lỗ và việc có bi chạm băng sau va chạm đầu.

| Trạng thái | Điều kiện chuyển |
| --- | --- |
| `WaitingForPlayers` | Đủ hai người chơi thì bắt đầu ván online. Chế độ tập có thể bắt đầu ngay |
| `Aiming` | Người tới lượt ngắm và đánh. Sau phạm lỗi, người kế tiếp xác nhận vị trí bi cái trước khi đánh |
| `Simulating` | Khóa thao tác đánh, ghi sự kiện vật lý và xử lý luật khi cú đánh kết thúc |
| `GameOver` | Công bố người thắng và lý do kết thúc ván |

### Quy ước luật cho bản đầu

- Cú phá hợp lệ cần có ít nhất một bi vào lỗ hoặc bốn bi mục tiêu chạm băng, đồng thời không làm rơi bi cái. Bàn vẫn mở sau cú phá hợp lệ. Người phá giữ lượt nếu có bi mục tiêu vào lỗ, nếu không thì chuyển lượt. Sau cú phá, nhóm bi được xác định khi một cú hợp lệ đưa bi thuộc đúng một nhóm xuống lỗ. Nếu ăn cả hai nhóm trong cùng một cú khi bàn đang mở, giữ bàn mở và giữ lượt. Khi đã phân nhóm, ăn ít nhất một bi của mình và không phạm lỗi thì giữ lượt, các cú hợp lệ còn lại chuyển lượt.
- Phạm lỗi khi bi cái vào lỗ, không chạm bi mục tiêu, chạm sai nhóm trước, hoặc sau va chạm đầu mà không có bi vào lỗ hay chạm băng. Khi bàn mở, bi số 8 không phải mục tiêu đầu tiên hợp lệ. Sau phạm lỗi thông thường, đối thủ được đặt bi cái ở vị trí hợp lệ bất kỳ trên mặt bàn. Vị trí phải nằm trong vùng chơi, ngoài miệng lỗ và không đè lên bi khác.
- Sau khi hết bi của nhóm mình từ cú trước, người chơi thắng nếu đưa bi số 8 vào lỗ trong cú hợp lệ. Vào bi số 8 quá sớm hoặc phạm lỗi cùng cú đưa số 8 vào lỗ thì thua. Riêng cú phá có bi số 8 vào lỗ thì xếp lại bàn và phá lại. Bản đầu chấp nhận bi số 8 vào bất kỳ lỗ nào.

**Nghiệm thu.** Chơi hết một ván. Kiểm tra bàn mở, phân nhóm, giữ lượt, đổi lượt, lỗi bi cái, lỗi chạm sai bi, đặt bi cái ở vị trí hợp lệ và không hợp lệ, thắng hợp lệ và thua khi đánh số 8 quá sớm.

## Giai đoạn 4 · Multiplayer thời gian thực

**Ngày 12–18**

- **Ngày 12–13.** Tạo endpoint WebSocket bằng Axum/Tokio. Tách phòng theo `instanceId` của phiên Activity. Xác thực người dùng và kiểm tra quyền tham gia phiên ở backend trước khi cấp kết nối vào phòng. Cấp hai ghế chơi, các kết nối còn lại là người xem. [Hướng dẫn phát triển Discord Activities](https://github.com/discord/discord-api-docs/blob/main/developers/activities/development-guides.mdx)
- **Ngày 14–16.** Chạy `rapier2d` và luật trên server. Dùng cùng quy ước tọa độ và các tham số vật lý đã chốt khi chơi offline. Client gửi ý định đánh và đặt bi cái. Server kiểm tra vai trò, lượt, trạng thái ván, giới hạn lực, tọa độ và mã yêu cầu trước khi áp dụng. Server chạy bước mô phỏng cố định, phát snapshot cho cả phòng và gửi trạng thái cuối ngay khi cú đánh kết thúc. Client nội suy vị trí giữa các snapshot để hiển thị mượt.
- **Ngày 17–18.** Lấy danh sách người đang kết nối vào Activity bằng `getInstanceConnectedParticipants` và cập nhật qua `ACTIVITY_INSTANCE_PARTICIPANTS_UPDATE`. Hiển thị tên và avatar theo SDK, lấy ghế và lượt từ Axum. Khi người chơi kết nối lại trong thời gian giữ ghế, xác thực lại rồi gửi snapshot đầy đủ. Nếu hết thời gian giữ ghế, kết thúc ván với lý do mất kết nối và giải phóng phòng khi đã trống. [Lệnh và sự kiện của Embedded App SDK](https://github.com/discord/discord-api-docs/blob/main/developers/developer-tools/embedded-app-sdk.mdx)

| Hướng | Tin nhắn dự kiến | Nội dung chính |
| --- | --- | --- |
| Client → server | `shoot` | Mã yêu cầu, góc ngắm, lực đánh |
| Client → server | `place` | Mã yêu cầu, tọa độ đặt bi |
| Client → server | `restart` | Mã yêu cầu, chỉ áp dụng khi ván đã kết thúc |
| Server → client | `joined`, `snapshot` | Ghế, lượt, nhóm bi, số thứ tự snapshot, tọa độ các bi và kết quả khi ván kết thúc |
| Server → client | `rejected` | Mã yêu cầu và lý do từ chối |

**Nghiệm thu.** Hai tài khoản chơi hết ván và tài khoản thứ ba vào giữa ván để xem. Cả ba nhận cùng lượt, vị trí cuối mỗi cú và kết quả. Server từ chối cú đánh sai lượt, cú đánh lặp và thao tác từ người xem. Thử mất mạng rồi kết nối lại và xác nhận hai phòng chạy độc lập.

## Giai đoạn 5 · Giao diện, âm thanh và triển khai

**Ngày 19–24**

- **Ngày 19–20.** Thêm âm thanh gậy chạm bi, bi va nhau và bi rơi lỗ. Phát hiệu ứng theo sự kiện cú đánh, giới hạn âm thanh lặp khi nhiều bi chạm cùng lúc, thêm nút tắt tiếng và rung nhẹ hình ảnh cho cú phá mạnh.
- **Ngày 21–22.** Giữ tỷ lệ bàn khi đổi kích thước viewport. Bố trí avatar, lượt và thanh lực để không che bàn. Kiểm tra chuyển đổi tọa độ ngắm sau khi đổi kích thước, ngắm và chỉnh lực bằng cảm ứng, cửa sổ thoại thu nhỏ trên PC và chế độ toàn màn hình trên điện thoại.
- **Ngày 23–24.** Build bằng `trunk build --release` và `cargo build --release -p server` sau khi đặt tên crate máy chủ là `server`. Triển khai bản web và Axum sau một origin HTTPS, với WebSocket qua WSS và hỗ trợ chuyển tiếp yêu cầu nâng cấp kết nối. Cập nhật URL Mapping cho môi trường triển khai. Smoke test tải asset WASM, OAuth, WebSocket và một ván đầy đủ. Lưu hướng dẫn xem log, kiểm tra tình trạng dịch vụ và quay về phiên bản trước khi bản mới có sự cố. [Mô hình nhúng và proxy của Discord Activities](https://github.com/discord/discord-api-docs/blob/main/developers/activities/how-activities-work.mdx)

**Nghiệm thu.** Hai người chơi hết một ván từ URL triển khai trong Discord, người thứ ba vào xem được, và cả desktop lẫn điện thoại đều thao tác được trong bố cục thử nghiệm. Âm thanh phát đúng tình huống và có thể tắt.

## Chạy dự án

Từ thư mục gốc, cài gói JavaScript và build client, sau đó khởi động Axum.

```bash
(cd client && npm ci && trunk build --locked --release)
cargo run --locked -p server
```

Mở `http://127.0.0.1:8080/` để tập. Hai lượt chơi có thể điều khiển trên cùng thiết bị. Giữ chuột trái và kéo ngang trên bàn để ngắm, hoặc vuốt ngang trên điện thoại, rồi kéo tay cầm thanh lực xuống trên PC màn hình rộng hoặc sang phải trên điện thoại dọc, rồi thả để đánh. Nhấn Space để đánh bằng lực mặc định. Sau phạm lỗi, bấm hoặc chạm một điểm hợp lệ để đặt bi cái. Camera phối cảnh luôn theo góc sau gậy.

Dùng [hướng dẫn triển khai Discord bằng tay](docs/discord-deploy.md) để cấu hình ứng dụng, tunnel và kiểm thử trong kênh thoại.

Khi chạy trong Discord, máy chủ bật phòng đối kháng nếu có `DISCORD_BOT_TOKEN` cùng thông tin OAuth của ứng dụng. Phòng giữ ghế để kết nối lại trong 30 giây và lưu trạng thái ván trong bộ nhớ của tiến trình máy chủ.

Chạy kiểm thử luật, mô phỏng và xử lý ghế bằng `cargo test --locked -p shared -p server`.

## Chỉnh mô hình bàn trong Blender

Mở `art/table-frame.blend` để chỉnh khung, chân và đế bàn. Từ thư mục gốc, chạy `blender --background --python-exit-code 1 --python art/export_table.py` để xuất lại mesh rồi build client bằng Trunk. Phần mesh dùng Z hướng lên và cùng đơn vị với bàn Bevy. Thêm `-- --rebuild-pockets` nếu cần tạo lại khung gỗ và khoan lại sáu hốc theo kích thước hiện tại.

## Vật lý và ép phê

Mở **Ép phê**, chạm vào hình bi cái hoặc dùng hai thanh trượt để chọn điểm đầu cơ chạm bi. Điểm phía trên tạo xoáy tới, phía dưới tạo xoáy kéo về và hai bên làm đổi góc bật băng. **Về tâm** đặt lại cú đánh chính tâm.

Bản tập và máy chủ tính lực ma sát mặt nỉ ở 120 Hz, theo dõi riêng trượt, lăn và xoáy ngang. Hệ số nỉ và băng được hiệu chỉnh cho bàn trong game. Bi chạy trên mặt bàn và kết quả va chạm vẫn do Rapier tính, theo mô hình gần đúng cho bida mặt phẳng. [Nghiên cứu va chạm băng của Mathavan và cộng sự](https://journals.sagepub.com/doi/10.1243/09544062JMES1964)

Bảng tỉ số hiển thị lượt hiện tại, số ván thắng và tiến độ nhóm bi. Khay bi hiện màu, số và kiểu trơn hoặc sọc theo thứ tự bi vào lỗ.

Bố cục vạch bàn tham khảo sơ đồ WPA. Bàn có vạch đầu, ba điểm chuẩn và đoạn dọc sau điểm xếp bi. Đỉnh cụm bi nằm tại điểm cuối bàn. [Sơ đồ bàn trong luật WPA](https://wpapool.com/wp-content/uploads/2025/10/2025.09.15-WPA-Rules-NP.pdf)

Trên PC, giữ chuột trái trên bàn và kéo ngang để ngắm. Kéo chuột xuống về phía mình để lên lực rồi thả để đánh. Nhấn Esc để hủy. Trên điện thoại, vuốt ngang trên bàn để ngắm. Kéo và thả tay cầm lực để đánh.


### Model bàn đang dùng

Game dùng thân bàn, hai chân đỡ, viền và dấu ngắm từ `Model_C0902014/pooltable.obj`. Chạy `python3 art/import_pooltable.py /duong-dan/pooltable.obj` rồi build lại client để xuất lại các mesh. Mặt nỉ, băng va chạm và hốc nhận bi khớp với kích thước bàn dùng chung giữa client và máy chủ.
