# RedGit

[**Tải bộ cài Windows x64 (MSI)**](https://github.com/yangchangvu/RedGit/releases/latest/download/RedGit-Rust-Setup-x64.msi) · [**Bản portable (ZIP)**](https://github.com/yangchangvu/RedGit/releases/latest/download/RedGit-Rust-win-x64.zip) · [Ghi chú phát hành và SHA-256](https://github.com/yangchangvu/RedGit/releases/latest)

Ứng dụng Git desktop gọn nhẹ cho Windows x64, viết hoàn toàn bằng **Rust** (`egui` / `eframe` với **DirectX 12 `wgpu`** và `Git for Windows`). Chạy trực tiếp một tệp thực thi duy nhất, không cần cài thêm .NET, Rust hay WebView.

## Cài đặt & Chạy

Cài [Git for Windows](https://git-scm.com/downloads/win) và kiểm tra `git --version` trong PowerShell. Với chức năng Git LFS, cài thêm Git LFS. Runtime C của Visual Studio đã được liên kết tĩnh nên `RedGit.exe` chạy ngay trên Windows mới cài.

- **MSI** — Chạy `RedGit-Rust-Setup-x64.msi` để cài riêng cho tài khoản Windows hiện tại. Mở **RedGit** trong Start Menu (tìm kiếm trên Windows bằng cả `red` lẫn `git` đều đề xuất). Bản mới tự nâng cấp đè lên bản cũ.
- **Portable** — Giải nén `RedGit-Rust-win-x64.zip` vào thư mục có quyền ghi, giữ thư mục `data` bên cạnh `RedGit.exe` rồi mở ứng dụng.
- **Dòng lệnh** — Chạy `RedGit.exe D:\path\to\repo` hoặc kéo thả thư mục repo vào cửa sổ. Hỗ trợ biến môi trường `REDGIT_GIT` (đường dẫn tuyệt đối tới `git.exe`) và `REDGIT_DATA` (thư mục cấu hình riêng).

Khi mở lần đầu, chọn **Open repository**, **Clone** hoặc **Initialize** (hoặc **Import from Fork** để nhập nhanh danh sách repo cục bộ).

## Tính năng nổi bật

- **Hiệu năng & Đồ họa native** — Vẽ giao diện trực tiếp bằng Rust + DirectX 12 (`wgpu`, fallback Vulkan/OpenGL), ưu tiên iGPU (`LowPower`), căn giữa màn hình khi khởi động, hỗ trợ tiếng Việt mượt với phông [Be Vietnam Pro](https://fonts.google.com/specimen/Be+Vietnam+Pro) nhúng sẵn.
- **Checkout nhanh thông minh** — Nhấn đúp vào commit cũ trong **All Commits**: nếu working tree sạch sẽ thì checkout ngay lập tức; nếu đang có file sửa chưa commit hoặc nhiều nhánh trên cùng commit, hộp thoại Checkout tự mở kèm cảnh báo và tùy chọn tự động *stash & restore* an toàn.
- **Clone thông minh** — Chọn thư mục cha, tự gợi ý tên thư mục con theo URL, hiển thị trước đường dẫn đích và cảnh báo nếu thư mục đã có dữ liệu (hỗ trợ **Open existing repository** ngay trong hộp thoại).
- **Chọn nhánh nhanh trong hộp thoại** — Gõ lọc hoặc dùng phím ↑/↓ và Enter; **Pull** (Rebase / Merge / Fast-forward only + auto-stash), **Push** (chọn nhánh local, remote, đích, upstream, tag, force-with-lease), **Fetch** (riêng từng nhánh hoặc tất cả remote, tag, prune).
- **Tiến trình Git theo từng tab** — Hộp thoại thu gọn vào thanh công cụ khi chạy, bấm để xem giai đoạn, tốc độ truyền, thời gian chạy và nút **Stop** dừng lệnh an toàn.
- **Local Changes & Giải quyết xung đột** — Chọn nhiều file/thư mục, stage/unstage từng hunk, tách ô **Commit title** (72 ký tự) và mô tả, tích hợp trình **Resolve conflicts** (UTF-8 tối đa 2 MiB) cùng **Use ours / Use theirs**.
- **Quản lý danh tính theo repo** — Bấm tên tài khoản ở góc phải để áp dụng danh tính tạm trong tab (**Use in tab**) hoặc gắn cố định theo repo (**Link** qua `gitvu.account`), tự khôi phục lịch sử tác giả từ reflog.
- **Cập nhật trực tiếp trong app** — Chọn **Help → Check for Updates** để kiểm tra bản phát hành mới nhất từ GitHub Releases, xác thực SHA-256, tự đóng app, cài đè MSI và tự mở lại bản mới.

## Phím tắt chính

| Phím | Thao tác |
| --- | --- |
| `Ctrl+O` / `Ctrl+L` | Mở repo |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | Local Changes, All Commits, Stashes |
| `Ctrl+0` | Nhảy về `HEAD` |
| `Ctrl+F` / `Ctrl+Shift+F` | Tìm trong vùng hiện tại / tìm commit |
| `Ctrl+P` | Quick Launch (tìm tab, repo và lệnh) |
| `Ctrl+T` / `Ctrl+W` / `Ctrl+Shift+T` | Tạo, đóng, mở lại tab |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Chuyển tab |
| `Space` / `Enter` / `Ctrl+Shift+S` | Stage hoặc unstage mục đang chọn |
| `Ctrl+Enter` | Commit |
| `Ctrl+Alt+Enter` | Stage các thay đổi đang hiện và commit |
| `Ctrl+Shift+Enter` | Commit rồi mở hộp thoại Push |
| `F1` / `F5` | Danh sách phím tắt / làm mới |

## Cấu hình & Sao lưu

- Bản cài MSI lưu cấu hình tại `%APPDATA%\gitVu\redgit-rust.json`; bản portable lưu trong thư mục `data` bên cạnh `RedGit.exe`.
- Khi chuyển máy hoặc cài lại Windows, chỉ cần sao lưu thư mục cấu hình trên (không đẩy lên repo vì chứa thông tin cá nhân) và các thư mục repo cục bộ.

## Build & Kiểm thử

Yêu cầu Rust stable MSVC, Visual Studio C++ Build Tools, Windows SDK và Git for Windows:

```powershell
cargo build --locked --release --target x86_64-pc-windows-msvc
cargo test --locked --release --target x86_64-pc-windows-msvc
cargo clippy --locked --release --target x86_64-pc-windows-msvc --all-targets --no-deps -- -D warnings
.\target\x86_64-pc-windows-msvc\release\RedGit.exe .
.\build\Publish.ps1 -SkipMsi
```

Để đóng gói cả MSI, dùng PowerShell 7 và WiX 5: `.\build\Publish.ps1 -WixPath <đường-dẫn-wix.exe>`. Khi đổi dependency, chạy `.\build\Notices.ps1` để cập nhật danh sách thành phần bên thứ ba.

---

Xem thêm [kiến trúc và thiết kế](DESIGN-RedGit.md), [giấy phép MIT](LICENSE) và [thành phần đóng gói](THIRD-PARTY-NOTICES.txt). Ý tưởng giao diện và trải nghiệm ban đầu có tham khảo một phần từ [SourceGit](https://github.com/sourcegit-org/sourcegit) và [Fork](https://git-fork.com/), toàn bộ kiến trúc và mã nguồn hiện tại được phát triển độc lập bằng Rust.
