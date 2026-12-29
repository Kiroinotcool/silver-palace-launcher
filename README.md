# Silver Palace Việt Hóa Launcher (v1.1)

Ứng dụng Windows gọn nhẹ viết bằng Rust (Win32 native, không cần runtime phụ) giúp tải, cài đặt, cập nhật và gỡ bản Việt hóa cho **Silver Palace** an toàn.

## Có gì mới ở v1.1

- **Giao diện mới chia 2 khu vực rõ ràng:** tách riêng **Khu vực Người chơi** (Cập nhật `.pak` từ GitHub nổi bật ở trên cùng, Cài bản cục bộ, Khôi phục gốc) và **Công cụ nâng cao** (Đồng bộ & Build `.pak`, Che UID, Mở OCR Overlay).
- **Nút Chọn thư mục (`Chọn...`):** mở hộp thoại chọn thư mục cài game trực quan thay vì phải gõ tay.
- **Huy hiệu Silver Palace tích hợp sẵn:** hiển thị sắc nét ngay cả khi không có file icon rời, cùng nhãn phiên bản `v1.1` và hộp nhật ký tự động cuộn xuống dòng mới nhất.
- **Hiển thị trạng thái đang tải** trực tiếp trên nút khi đang kiểm tra/tải `.pak` từ GitHub.

## Tính năng chính

- **Cập nhật bản Việt hóa từ GitHub Releases:** Tự động lấy file `.pak` mới nhất từ [`Kiroinotcool/silver-palace-viet-hoa`](https://github.com/Kiroinotcool/silver-palace-viet-hoa/releases/latest) và kiểm tra mã băm SHA-256 trước khi ghi vào game.
- **Cài Việt hóa / Khôi phục tiếng Anh gốc:** Sao lưu tự động, chỉ cho phép thao tác khi game đã tắt hoàn toàn để tránh xung đột.
- **Tự động xin quyền Admin (UAC)** khi thư mục game nằm trong `C:\Program Files\...`.
- **Công cụ nâng cao:** Đồng bộ & đóng gói lại `.pak`, bật/tắt **Che UID**, và mở **OCR Overlay**.

## Tải về & Sử dụng

1. Vào mục [**Releases**](https://github.com/Kiroinotcool/silver-palace-launcher/releases/latest) và tải `silver-palace-launcher.exe`.
2. Đảm bảo đã **tắt hẳn game Silver Palace**.
3. Chạy `silver-palace-launcher.exe`, dùng nút **Chọn...** nếu game không ở thư mục mặc định, rồi bấm **Cập Nhật Bản Việt Hóa Mới Nhất Từ GitHub (.pak)**.

## Tự build từ mã nguồn

Yêu cầu [Rust](https://rustup.rs/) (Windows MSVC toolchain):

```powershell
cargo test
cargo build --release
```

File thực thi sau khi build nằm tại `target\release\silver-palace-launcher.exe`.
