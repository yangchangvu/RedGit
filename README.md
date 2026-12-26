# RedGit · Rust 0.2.3

[**Tải bộ cài Windows x64**](https://github.com/yangchangvu/RedGit/releases/latest/download/RedGit-Rust-Setup-x64.msi) · [**Bản portable**](https://github.com/yangchangvu/RedGit/releases/latest/download/RedGit-Rust-win-x64.zip) · [Ghi chú phát hành và SHA-256](https://github.com/yangchangvu/RedGit/releases/latest)

Ứng dụng Git desktop cho Windows x64. Phần giao diện và xử lý của RedGit viết bằng Rust, dùng egui/eframe với OpenGL và gọi Git for Windows. Chương trình chạy trực tiếp, không cần cài .NET, Rust hay WebView.

## Chạy

Cài [Git for Windows](https://git-scm.com/downloads/win) và kiểm tra `git --version` trong PowerShell. Với chức năng Git LFS, máy cần thêm Git LFS. Bản này yêu cầu driver hỗ trợ OpenGL. Từ 0.2.1, runtime C của Visual Studio được liên kết tĩnh để EXE chạy trên Windows mới cài mà không cần VCRUNTIME140.dll riêng.

- **Portable** — Giải nén `RedGit-Rust-win-x64.zip` vào thư mục có quyền ghi, giữ thư mục `data` bên cạnh `RedGit.exe` rồi mở ứng dụng.
- **MSI** — Chạy `RedGit-Rust-Setup-x64.msi` để cài riêng cho tài khoản Windows hiện tại. Mở **RedGit Rust** trong Start. Bộ cài chưa ký Authenticode. Nó nâng cấp bản Rust Preview đã cài qua MSI và giữ riêng bản Avalonia 2026.26.2.
- **Dòng lệnh** — Chạy `RedGit.exe D:\RedGit` hoặc kéo thư mục repo vào cửa sổ. Dùng `REDGIT_GIT` để chỉ định đường dẫn tuyệt đối đến Git khi cần. Dùng `REDGIT_DATA` để chỉ định thư mục cấu hình riêng.

Khi mở lần đầu, chọn **Open repository**, **Clone** hoặc **Initialize**. **Import from Fork** lấy các đường dẫn checkout hợp lệ từ danh sách cục bộ của Fork.

## Clone vào thư mục có dữ liệu

Chọn **Clone…**, dán URL hoặc đường dẫn đến repo nguồn, rồi bấm **Browse…** ở mục **Parent folder**. Mặc định RedGit thêm một thư mục con đặt theo tên repo. Ví dụ, với `https://github.com/yangchangvu/RedGit.git` và thư mục cha `D:\dev\exts`, đích là `D:\dev\exts\RedGit`.

- Sửa **Folder name** để đặt tên khác, hoặc bấm **Auto** để dùng lại tên theo URL. Kiểm tra đường dẫn đầy đủ ở **Clone into**.
- Nếu đã tạo sẵn một thư mục trống và muốn dùng trực tiếp, bỏ chọn **Create a new folder for this repository**. Khi đích có dữ liệu, hộp thoại giữ nguyên lựa chọn và cho đổi đường dẫn. Nếu đó là repo, bạn có thể mở nó bằng **Open existing repository**.
- **Advanced options** cho phép chọn nhánh ban đầu, clone cả submodule hoặc chỉ lấy lịch sử gần nhất.

## Chọn nhánh trong hộp thoại

Bấm mũi tên trong ô nhánh để chọn, hoặc gõ để lọc các nhánh đã có thông tin trên máy. Khi danh sách mở, dùng ↑/↓ rồi Enter để chọn. Esc khôi phục giá trị trước khi sửa. Nếu nhánh từ xa chưa hiện, hãy Fetch để cập nhật danh sách.

- **Pull** hiển thị hướng từ nhánh remote vào nhánh đang checkout. Chọn Rebase, Merge hoặc Fast-forward only, kèm tùy chọn tạm cất thay đổi. Nếu nhánh local đã thay đổi trước khi chạy, RedGit dừng để bạn kiểm tra lại.
- **Push** cho chọn nhánh local, remote và tên nhánh đích. Kiểm tra chiều mũi tên trước khi xác nhận. Có thể đặt upstream, gửi tag hoặc mở Advanced options để dùng force-with-lease hay bỏ qua hook.
- **Fetch** cho chọn một nhánh, để trống để lấy các nhánh theo cấu hình của remote, hoặc chọn tất cả remote khi có nhiều remote. Có tùy chọn tải tag và prune các nhánh theo dõi đã cũ.
- Các số ↑/↓ dựa trên dữ liệu theo dõi cục bộ của nhánh hiện tại. Danh sách nhánh cũng có trong Checkout, Merge, Rebase, Reset và khi chọn điểm bắt đầu cho nhánh hoặc tag.

## Cập nhật từ GitHub Releases

- Chọn **Help → Check for Updates**. Ứng dụng kiểm tra bản ổn định tại `yangchangvu/RedGit` khi bạn yêu cầu. Bản thử nghiệm không xuất hiện trong danh sách cập nhật này.
- Với MSI, khi có bản mới, hoàn thành các lệnh Git và lưu bản nháp commit trước. Nhấn **Download, close and install** để tải gói, kiểm tra kích thước và SHA-256 theo thông tin GitHub, rồi mở Windows Installer. Sau khi cài xong, mở lại **RedGit Rust** từ Start.
- Với bản portable, tải ZIP, giải nén vào thư mục mới và chuyển thư mục `data` sau khi thoát ứng dụng. Có thể tải trực tiếp các gói qua liên kết đầu trang nếu máy thiếu curl hoặc không kết nối được API GitHub.
- Kiểm tra SHA-256 giúp phát hiện tệp tải lỗi. Gói và mã đối chiếu cùng đến từ GitHub, nên cần tin cậy tài khoản phát hành. Không có cập nhật tự động khi khởi động.

## Chuyển sang máy mới hoặc cài lại Windows

1. Thoát ứng dụng sau khi Git chạy xong. Sao lưu riêng thư mục `%APPDATA%\gitVu` hoặc thư mục `data` của bản portable nếu cần giữ workspace, giao diện và các hồ sơ danh tính. Các tệp này có thể chứa thông tin riêng tư, không đưa lên repo.
2. Đẩy các commit và nhánh cần giữ. Sao lưu cả checkout, kể cả thư mục ẩn `.git`, nếu cần giữ thay đổi chưa commit, stash, reflog, nhánh cục bộ hoặc `gitvu.account`. Worktree liên kết còn phụ thuộc vào thư mục Git chung của repo chính.
3. Trên máy mới, cài Git for Windows trước rồi cài MSI hoặc giải nén ZIP ở trên. Nếu có sao lưu, khôi phục cấu hình đúng vị trí trước khi mở. Dùng **Ctrl+O** để mở lại repo nếu đường dẫn thay đổi. Đăng nhập lại bằng Git Credential Manager hoặc cấu hình SSH phù hợp. Tên và email commit không khôi phục quyền truy cập dịch vụ.

## Thao tác trong bản 0.2

- Trong cây file, nhấp vào tên thư mục để chọn. Nhấp đúp hoặc bấm mũi tên để đóng mở. Trong Local Changes, kiểm tra những đường dẫn đã chọn trước khi stage hoặc unstage.
- Ô **Commit title** có bộ đếm 72 ký tự để tham khảo. Enter chuyển sang mô tả. Dán nội dung nhiều dòng vào ô tiêu đề để tách dòng đầu khỏi nội dung. Ctrl+Enter gửi commit.
- Pull, Push và Fetch mở từ nút tương ứng. Khi xác nhận, hộp thoại thu vào giữa toolbar. Bấm vào tiến trình để xem đích, thời gian, đầu ra Git gần nhất và thông tin truyền dữ liệu nếu Git cung cấp. Phần trăm chỉ thuộc giai đoạn đang chạy. Khi Git im lặng, thời gian vẫn được cập nhật. Tắt hiệu ứng trong **Appearance → Reduce motion**.
- [Be Vietnam Pro](https://fonts.google.com/specimen/Be+Vietnam+Pro) được nhúng trong EXE để hiển thị tiếng Việt, không cần cài phông riêng.

## Làm việc

- **All Commits** — Nhấp một dòng để xem commit. Nhấp đúp để xem Changes. Giữ Ctrl và chọn dòng thứ hai để so sánh từ commit đã chọn đến commit mới. Chọn nhánh ở sidebar để lọc. Nhấp phải vào commit hoặc file để mở các lệnh liên quan.
- **Changes / File Tree** — Xem diff, duyệt file ở commit, tìm kiếm, xem Blame hoặc lịch sử của một file. **Appearance** chuyển giữa diff một cột và hai cột, đổi giao diện sáng/tối, vị trí chi tiết và Reduce motion.
- **Local Changes** — Chọn file hoặc nhiều file bằng Ctrl và Shift. Nhấp đúp để stage hoặc unstage. Dùng nút trên diff để thao tác từng hunk khi có thể. Kiểm tra index trước khi commit. **Hidden** chỉ lọc giao diện. File đã stage vẫn có trong commit dù bị ẩn. Xung đột luôn hiện.
- **Xung đột** — Nhấp phải vào file, chọn **Resolve conflicts** để ghép hoặc sửa nội dung, xem lại rồi ghi và stage. Trình sửa hỗ trợ file UTF-8 tối đa 2 MiB. **Use ours** và **Use theirs** thay file theo phía tương ứng của Git và stage kết quả.
- **Repository** — Các lệnh mạng, nhánh, tag, merge, reset và rebase. Interactive rebase làm việc trên tối đa 50 commit tuyến tính cuối nhánh, dừng trước merge hoặc commit gốc. Kiểm tra kế hoạch trước khi ghi lại lịch sử.
- **Tools** — Nhật ký, thống kê trên phần lịch sử đang tải, patch, archive, bisect, LFS, submodule, worktree và dọn dẹp. **Stop** yêu cầu dừng lệnh đang chạy, không hoàn tác phần Git đã thực hiện.
- **Tài khoản** — Bấm tên ở góc phải. **Use in tab** áp dụng danh tính tạm cho lệnh Git trong tab đó. **Link** dùng include tương đối `gitvu.account` trong cấu hình cục bộ, ảnh hưởng cả Git bên ngoài và các worktree chung repo. Git vẫn quản lý xác thực qua credential helper hoặc SSH. Chỉ nhập username, không nhập mật khẩu hay token.

| Phím | Thao tác |
| --- | --- |
| Ctrl+O / Ctrl+L | Mở repo |
| Ctrl+1 / Ctrl+2 / Ctrl+3 | Local Changes, All Commits, Stashes |
| Ctrl+0 | Về HEAD |
| Ctrl+F / Ctrl+Shift+F | Tìm trong vùng hiện tại / tìm commit |
| Ctrl+P | Tìm tab, repo và lệnh |
| Ctrl+T / Ctrl+W / Ctrl+Shift+T | Tạo, đóng, mở lại tab |
| Ctrl+Tab / Ctrl+Shift+Tab | Chuyển tab |
| Space / Enter / Ctrl+Shift+S | Stage hoặc unstage mục được chọn |
| Ctrl+Enter | Commit |
| Ctrl+Alt+Enter | Stage những thay đổi đang hiện và commit |
| Ctrl+Shift+Enter | Commit rồi mở hộp thoại Push trên tab đang xem |
| F1 / F5 | Danh sách phím tắt / làm mới |

## Cấu hình và phạm vi

Bản cài dùng `%APPDATA%\gitVu\redgit-rust.json`. Bản portable lưu ở `data`. Khi chưa có cấu hình Rust, ứng dụng đọc các trường tương thích trong `preference.json` cùng thư mục và quy tắc ẩn trong `gitvu.uistates`. Cấu hình cũ được giữ riêng. Đóng cửa sổ bình thường để lưu workspace và tùy chọn Rust.

Bản Rust chưa có Git Flow chuyên biệt, custom actions, công cụ AI, đầy đủ hệ thống dịch và mọi tùy chọn nâng cao của bản Avalonia. Chưa xác nhận đăng nhập dịch vụ thật, ký commit phần cứng, màn hình DPI hỗn hợp hoặc repo sản xuất rất lớn. Không chạy hai phiên bản cùng ghi trên một worktree. Các lệnh sửa lịch sử, xóa, discard và push có tác dụng thật.

## Build và kiểm thử

Dùng Rust stable MSVC, Visual Studio C++ Build Tools, Windows SDK và Git. Chạy từ thư mục gốc.

```powershell
cargo build --locked --release --target x86_64-pc-windows-msvc
cargo test --locked --release --target x86_64-pc-windows-msvc
cargo clippy --locked --release --target x86_64-pc-windows-msvc --all-targets --no-deps -- -D warnings
.\target\x86_64-pc-windows-msvc\release\RedGit.exe .
.\build\Publish.ps1 -SkipMsi
```

Để tạo cả MSI, dùng PowerShell 7 và WiX 5. Chạy `.\build\Publish.ps1 -WixPath <đường-dẫn-wix.exe>`. Script kiểm tra rồi ghi gói vào `dist`, không tự cài đặt. Khi đổi dependency, chạy `.\build\Notices.ps1` sau khi build cho Windows để cập nhật danh sách thành phần.

Xem [thiết kế và cách đo](DESIGN-RedGit.md), [giấy phép MIT](LICENSE) và [thành phần đóng gói](THIRD-PARTY-NOTICES.txt). Phiên bản Avalonia có tại commit `e305981c` trên nhánh [legacy/avalonia](https://github.com/yangchangvu/RedGit/tree/legacy/avalonia). Bản mới giữ biểu tượng và cách bố trí của RedGit, vốn phát triển từ [SourceGit](https://github.com/sourcegit-org/sourcegit/tree/50d7101d461be04c6871f8fbe9a2ed53c7633689). [Fork](https://git-fork.com/) là tham khảo trải nghiệm thao tác.
