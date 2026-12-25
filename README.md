# Chụp Nhanh

Ứng dụng chụp và ghi chú màn hình cho Windows, viết bằng Rust thuần Win32. Một file `.exe` khoảng 330 KB, không cần cài thêm gì.

![Màn hình chụp](docs/demo.png)

## Cài đặt

Tải `ChupNhanh-Setup-x.y.z.exe` ở mục [Releases](../../releases/latest) rồi chạy, không cần quyền quản trị. Bản `Portable` chạy thẳng, không cần cài.

File chưa có chữ ký số nên Windows SmartScreen có thể cảnh báo ở lần chạy đầu: bấm **More info → Run anyway**.

## Cách dùng

Ứng dụng nằm ở khay hệ thống. Bấm **Ctrl+Alt+A**, **Print Screen**, hoặc bấm vào biểu tượng ở khay để chụp.

Nếu Print Screen mở công cụ chụp của Windows: vào *Cài đặt → Trợ năng → Bàn phím*, tắt mục dùng phím Print Screen để mở công cụ chụp, rồi mở lại Chụp Nhanh.

| Thao tác | Kết quả |
|---|---|
| Kéo chuột | Chọn vùng |
| Bấm một cái | Lấy cả màn hình |
| Enter / Ctrl+C | Sao chép để dán vào chat |
| Ctrl+S | Lưu PNG hoặc JPEG |
| Ctrl+Z / Ctrl+Y | Hoàn tác / Làm lại |
| Phím mũi tên | Nhích vùng chọn từng điểm ảnh |
| Giữ Shift khi vẽ | Hình vuông, hình tròn, góc 45° |
| Esc | Thoát |

Công cụ: di chuyển, bút, đường thẳng, mũi tên, khung, elip, bút dạ quang, chữ, đánh số, che mờ; 7 màu và 3 cỡ nét.

## Tự biên dịch

```powershell
cargo test
cargo build --release
```

Bộ cài cần Inno Setup 6: `ISCC installer\setup.iss`. Đẩy tag `v*` lên GitHub thì Actions tự build và đăng bản phát hành.
