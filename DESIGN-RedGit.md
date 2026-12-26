# Thiết kế RedGit

## Kiến trúc tổng quan

RedGit là ứng dụng Git desktop viết hoàn toàn bằng Rust cho Windows x64. Giao diện ban đầu có tham khảo một phần bố cục từ SourceGit và trải nghiệm thao tác từ Fork, nhưng toàn bộ lõi xử lý, giao diện đồ họa, bộ cập nhật và đóng gói hiện tại được xây dựng mới độc lập bằng Rust.

Giao diện vẽ trực tiếp bằng `egui` / `eframe` sử dụng **DirectX 12 (`wgpu`, fallback Vulkan/OpenGL)** trên Windows, ưu tiên GPU tích hợp (`LowPower`) và đồng bộ DWM (`AutoVsync`) để tránh chớp nháy trên màn hình tần số quét cao. Không có lớp web, không có IPC tới tiến trình UI trung gian và không cần runtime ngoài.

`Git for Windows` đảm nhiệm giao thức mạng, cấu hình, index, hooks, xác thực và các lệnh thao tác repo. Có thể đặt biến môi trường `REDGIT_GIT` để chỉ định bản Git cụ thể. Mặc định, luồng đọc ưu tiên bản Git trong `ucrt64` hoặc `mingw64`, luồng ghi dùng `git` trên `PATH`.

Cách giới hạn phạm vi danh tính theo tab và phân loại sự kiện có tham khảo một phần từ [GitComet](https://github.com/Auto-Explore/GitComet). Mỗi tab quản lý trạng thái và tiến trình Git độc lập; tài khoản tạm thời được truyền qua biến môi trường của tiến trình Git con để không làm ảnh hưởng cấu hình toàn cục.

## Cấu trúc mã nguồn

| Vùng | Trách nhiệm |
| --- | --- |
| `src/main.rs` | Khởi tạo viewport (`centered: true`), cấu hình renderer DirectX 12 `wgpu` và kiểm tra backend |
| `src/app.rs`, `src/app/` | Trạng thái tab, workspace, lịch sử commit, checkout nhanh, danh sách file, xử lý xung đột, phím tắt, hộp thoại và cập nhật |
| `src/style.rs` | Phông chữ (`Be Vietnam Pro` + hệ thống), palette sáng/tối, thanh chia, hover và chuyển động |
| `src/engine.rs` | Đọc status, refs, lịch sử, chi tiết commit, tree, blame và diff bằng phân tách NUL |
| `src/worker.rs` | Pool luồng đọc nền, hợp nhất yêu cầu chờ, file watcher và đánh thức UI |
| `src/actions/` | Dựng tham số lệnh Git an toàn, hộp thoại Pull/Push/Fetch/Clone/Checkout, interactive rebase và theo dõi tiến trình |
| `src/diff/`, `src/images.rs` | Lập chỉ mục dòng, diff một/hai cột, highlight cú pháp, chọn văn bản, thao tác từng hunk và xem ảnh |
| `src/identity.rs`, `src/config.rs` | Quản lý danh tính repo, khôi phục từ reflog, lưu workspace và thư mục portable |

## Hiệu năng & Chuyển động

- Khi chọn commit, RedGit lấy metadata và danh sách file bằng một lần gọi Git, chỉ tải nội dung diff khi cần. Các truy vấn cũ bị hủy kết quả bằng số thứ tự theo từng tab.
- Mỗi tab cache tối đa 64 chi tiết commit và 16 diff lịch sử (< 256 KiB). Khi con trỏ dừng ~85 ms trên một commit, ứng dụng đọc trước chi tiết để chuyển đổi gần như tức thì.
- Watcher gom sự kiện thay đổi file theo cửa sổ ~240 ms. Danh sách commit, file và dòng diff đều render ảo hóa theo vùng nhìn thấy.
- Chuyển động UI tuân theo tùy chọn **Reduce motion**, tránh vòng lặp render liên tục khi rảnh.

## Đo đạc tham khảo (Windows x64 Release)

Chạy lại bằng `cargo test --locked --release -- --nocapture`:

| Bài đo | Kết quả |
| --- | ---: |
| Chọn commit tới diff đầu, 8 lần chưa cache (trung vị) | 51,04 ms |
| Chọn lại, 16 lần đã cache (trung vị) | 0,88 ms |
| Dựng cây 12.478 thay đổi giả lập trong RAM | 1,03 ms |
| Chuyển tab tới khi dựng xong hình học (trung vị) | 0,15 ms |
| Lập chỉ mục diff 32.000 dòng (trung vị) | 2,87 ms |
| Working set khi mở repo RedGit | ~85 MiB |

Có thể chụp nhanh giao diện từ dòng lệnh bằng `RedGit.exe D:\dev\RedGit --preview D:\path\preview.png diff` (các chế độ: `history`, `changes`, `diff`, `dark`, `image`, `pull`, `push`, `updates`).

## Đóng gói & Cập nhật (Windows x64)

- **Liên kết tĩnh MSVC runtime:** Không phụ thuộc `VCRUNTIME140.dll` rời trên Windows mới cài.
- **Bộ cài MSI (`build/RedGit.wxs`):** Cài per-user bằng WiX 5, dùng trực tiếp icon nhúng trong `RedGit.exe` để shortcut ghim trên Taskbar không bị mất icon khi nâng cấp, tạo shortcut Start Menu **RedGit** và **Git - RedGit** để tìm được bằng cả `red` lẫn `git`.
- **Cập nhật trực tiếp (`src/app/update.rs`):** Kiểm tra bản ổn định mới nhất qua GitHub Releases HTTPS, xác thực kích thước + SHA-256, chạy helper ẩn (`CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP`) chờ tiến trình cũ đóng hẳn, nâng cấp đè bằng `msiexec /i ... /qb! /norestart`, dọn tệp tạm và tự mở lại RedGit.
