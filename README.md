# Silver Palace Việt Hóa Launcher (v1.0)

Ứng dụng Windows gọn nhẹ viết bằng Rust (Win32 native, không cần runtime phụ) giúp cài đặt, cập nhật và gỡ bản Việt hóa cho **Silver Palace** an toàn.

## Tính năng chính

- **Cập nhật bản Việt hóa từ GitHub Releases:** Tự động lấy file `.pak` mới nhất từ [`Kiroinotcool/silver-palace-viet-hoa`](https://github.com/Kiroinotcool/silver-palace-viet-hoa/releases/latest) và kiểm tra mã băm SHA-256 trước khi ghi vào game.
- **Cài Việt hóa / Khôi phục tiếng Anh gốc:** Sao lưu tự động, chỉ cho phép thao tác khi game đã tắt hoàn toàn để tránh xung đột hoặc bị kiểm tra file bất thường.
- **Tự động xin quyền Admin (UAC)** khi thư mục game nằm trong `C:\Program Files\...`.
- **Tùy chọn Che UID** khi đóng gói `.pak` nội bộ.
- Giao diện tối (Dark Mode) theo phong cách Victorian-Noir.

## Tải về & Sử dụng

1. Vào mục [**Releases**](https://github.com/Kiroinotcool/silver-palace-launcher/releases/latest) và tải `silver-palace-launcher.exe`.
2. Đảm bảo đã **tắt hẳn game Silver Palace**.
3. Chạy `silver-palace-launcher.exe`, kiểm tra đường dẫn thư mục game rồi bấm **Cập nhật bản Việt hóa** (hoặc **Cài Việt hóa** / **Khôi phục gốc**).

## Tự build từ mã nguồn

Yêu cầu [Rust](https://rustup.rs/) (Windows MSVC toolchain):

```powershell
cargo test
cargo build --release
```

File thực thi sau khi build nằm tại `target\release\silver-palace-launcher.exe`.
