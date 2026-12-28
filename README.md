# Chụp Nhanh

Ứng dụng chụp và ghi chú màn hình cho Windows, viết bằng Rust thuần Win32. Một file `.exe` khoảng 330 KB, không cần cài thêm gì.

![Màn hình chụp](docs/demo.png)

## Cài đặt

**[Tải bộ cài](https://github.com/Tuanngo-02/chup-nhanh/releases/latest/download/ChupNhanh-Setup.exe)** rồi chạy, không cần quyền quản trị. Bản `Portable` ở mục [Releases](../../releases/latest) chạy thẳng, không cần cài.

File chưa có chữ ký số nên Windows SmartScreen có thể cảnh báo ở lần chạy đầu: bấm **More info → Run anyway**.

## Cách dùng

Ứng dụng nằm ở khay hệ thống. Bấm **Ctrl+Alt+X** hoặc bấm vào biểu tượng ở khay để chụp. Print Screen cũng dùng được nếu chưa có ứng dụng nào khác giữ.

Đổi phím: nhấp phải vào biểu tượng ở khay, chọn **Đổi phím tắt…** rồi nhấn tổ hợp phím mới.

Mỗi ngày một lần, ứng dụng hỏi GitHub số phiên bản mới nhất và báo ở khay nếu có bản mới; bạn đồng ý thì mới tải và cài. Ngoài việc đó ứng dụng không dùng mạng, và không gửi ảnh hay thông tin nào đi. Tắt ở menu khay: **Tự báo khi có bản mới**.

| Thao tác | Kết quả |
|---|---|
| Kéo chuột | Chọn vùng |
| Bấm một cái | Lấy cả màn hình |
| Enter / Ctrl+C | Sao chép để dán vào chat |
| Ctrl+S | Lưu PNG hoặc JPEG |
| Ctrl+Z / Ctrl+Y | Hoàn tác / Làm lại |
| Lăn chuột khi dùng cục tẩy | Chỉnh cục tẩy to nhỏ |
| Phím mũi tên | Nhích vùng chọn từng điểm ảnh |
| Giữ Shift khi vẽ | Hình vuông, hình tròn, góc 45° |
| Esc | Thoát |

Công cụ: di chuyển, bút, đường thẳng, mũi tên, khung, elip, bút dạ quang, chữ, đánh số, che mờ, cục tẩy; 7 màu và 3 cỡ nét.

## Tự biên dịch

```powershell
cargo test
cargo build --release
```

Bộ cài cần Inno Setup 6: `ISCC installer\setup.iss`. Đẩy tag `v*` lên GitHub thì Actions tự build và đăng bản phát hành.
