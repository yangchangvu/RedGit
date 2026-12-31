# RedGit

[**Tải bộ cài Windows x64 (MSI)**](https://github.com/yangchangvu/RedGit/releases/latest/download/RedGit-Rust-Setup-x64.msi) · [**Bản portable (ZIP)**](https://github.com/yangchangvu/RedGit/releases/latest/download/RedGit-Rust-win-x64.zip) · [Ghi chú phát hành và SHA-256](https://github.com/yangchangvu/RedGit/releases/latest)

Ứng dụng Git desktop gọn nhẹ cho Windows x64, viết hoàn toàn bằng **Rust** (`egui` / `eframe` với **DirectX 12 `wgpu`** và `Git for Windows`). Chạy trực tiếp một tệp thực thi duy nhất, không cần cài thêm .NET, Rust hay WebView.

## Xử lý xung đột và mở Console (v0.2.26)

- Khi Git còn báo xung đột, **Pull** sẽ mở trình xử lý cho file đang chọn hoặc file xung đột đầu tiên. Nếu file đã hết dấu xung đột, so sánh bản đang lưu với **Ours** và **Theirs**, rồi chọn **Mark resolved** để stage đúng file đó. RedGit kiểm tra lại nội dung và trạng thái Git trước khi stage. Pull không tự chạy lại.
- Với xung đột văn bản mà hai phía sửa các dòng riêng biệt, **Combine edits** đề xuất kết quả khi đối chiếu được từng dòng với bản gốc. Kiểm tra kết quả rồi chọn **Save resolution → Save & review**. Nếu Git đã cập nhật nhánh nhưng gặp xung đột lúc áp dụng lại stash, RedGit báo cần xử lý.
- Trên Windows, **Console** mở cửa sổ lệnh riêng tại thư mục repo. Đường dẫn có dấu cách và ký tự đặc biệt được truyền trực tiếp cho Windows.

## Chọn thư mục và xử lý nhiều file (v0.2.25)

- Trong **Unstaged**, chọn thư mục hoặc dùng Ctrl và Shift để chọn nhiều file. Nhấp chuột phải hoặc bấm **Delete** để xem danh sách trước khi xác nhận. Các thư mục con và file được chọn có nền liền nhau.
- **Discard** hoàn tác phần chưa stage và giữ nguyên index. **Delete** xóa vĩnh viễn file chưa được Git theo dõi. Với vùng chọn hỗn hợp, menu cho phép xử lý riêng từng nhóm hoặc dùng **Discard & delete**.
- **Enter** xác nhận, **Esc** hủy. RedGit chỉ xử lý danh sách file trong hộp thoại, bỏ qua file ẩn, file ngoài bộ lọc, submodule và file xung đột.

## Lấy nhánh mới và xem lỗi Git (v0.2.24)

- Bấm biểu tượng tải xuống bên cạnh **Remotes** hoặc mở **Repository → Get remote branch**. Chọn nhánh từ danh sách hoặc gõ tên, giữ tên local mặc định hoặc nhập tên khác, rồi bấm **Fetch & switch**. RedGit tạo nhánh local theo dõi nhánh đã chọn. Nếu nhánh local đã theo dõi đúng nhánh remote, RedGit chuyển sang nhánh đó và giữ nguyên các commit local. Dùng **Pull** để tích hợp thay đổi sau khi chuyển.
- Khi có thay đổi chưa commit, bạn có thể chọn stash trước khi chuyển nhánh. RedGit chỉ stash sau khi fetch thành công, sau đó áp dụng lại thay đổi và giữ bản dự phòng trong **Stashes**.
- Lỗi thao tác Git hiện trong hộp thoại của repo với **Copy details** và **OK**. Khi đổi nhánh có thể ghi đè file, bấm **Local Changes** để xem lại.

## Xem media và ổn định thanh cuộn (v0.2.23)

- Sửa hiện tượng thanh cuộn ngang và dọc nhấp nháy khi đổi từ diff dài sang diff ngắn hoặc dùng màn hình có tỉ lệ hiển thị lẻ.
- Xem video, âm thanh và GIF trong Local Changes, Changes và File Tree. Chọn **Before** hoặc **After** khi có cả hai phiên bản. Hỗ trợ thêm ảnh BMP và WebP tĩnh.
- Video và âm thanh dùng bộ giải mã có sẵn của Windows. Định dạng nhận diện gồm MP4, M4V, MOV, WebM, WMV, MP3, WAV, FLAC, M4A, AAC, OGG và Opus. Hỗ trợ phát thực tế tùy codec trên máy.
- Chỉ giải mã khi chọn file. GIF và video nhỏ (tối đa 16 MiB cho video) hiện khung hình đầu sau khi dừng chọn. Bấm **Play** để phát. Đổi file, phiên bản hoặc repo sẽ dừng phát.
- Giới hạn xem trước là 64 MiB cho video và âm thanh, 24 MiB và 4 triệu pixel mỗi khung cho GIF. RedGit đọc dữ liệu Git cục bộ, không tự tải nội dung từ Git LFS.

## Thanh cuộn cho danh sách và bản diff (v0.2.22)

- **Unstaged**, **Staged** và **Diff** có thanh cuộn riêng theo kiểu History. Khi nội dung vượt khung, vị trí cuộn luôn hiện cả khi chuột ở ngoài vùng đó.
- Sidebar, danh sách repo, Quick Launch, cây file và các danh sách trong hộp thoại dùng cùng kiểu thanh cuộn. Khi xem file và Blame, thanh ngang giữ nguyên phạm vi khi cuộn qua các dòng ngắn.

## Thanh cuộn History và nền hộp thoại (v0.2.21)

- Thanh cuộn hiện ở mép phải khi danh sách commit, thông tin commit hoặc danh sách file dài hơn khung. Tay kéo vẫn nhìn thấy khi rê chuột ra ngoài. Cột thời gian chừa khoảng riêng cho thanh cuộn.
- Trong chế độ tối, lớp phủ xám xanh và bóng mềm giúp tách hộp thoại khỏi nội dung phía sau. Chế độ sáng giữ lớp phủ tối như trước.

## Chuyển repo và xem commit (v0.2.20)

- **Preferences → Repositories → Keep the same view when switching repositories** được bật mặc định. Khi đổi repo, RedGit giữ Local Changes hoặc History và tab Commit, Changes hoặc File Tree. Bản nháp, file, bộ lọc và mã commit vẫn thuộc riêng từng repo. Bỏ chọn để quay lại chế độ mỗi repo có góc xem riêng.
- Tab **Commit** hiển thị tiêu đề nổi bật, tự xuống dòng. Mô tả được tách khỏi thông tin tác giả, thời gian và commit cha.
- Ở **Local Changes**, vùng Description luôn đủ chỗ cho ít nhất 2,5 dòng. Kéo thanh chia phía trên nếu cần thêm chỗ.
- Quick Launch giữ chiều cao theo số hàng trọn vẹn khi mở lại hoặc thay đổi kích thước cửa sổ. Tên repo và đường dẫn nằm ở hai cột.

## Quick Launch và giao diện (v0.2.19)

- **Ctrl+P** mở ô tìm kiếm. Repo đã ghim, tab đang mở, repo gần đây và repo trên máy dùng chung danh sách với Repository Manager. Mỗi đường dẫn hiện một lần. Chọn repo đã mở để chuyển tab.
- Gõ tên, một phần đường dẫn hoặc phím tắt. Dùng `@` để chỉ tìm repo và `>` để chỉ tìm lệnh. Bấm tiêu đề nhóm hoặc **Tab** để đổi nhóm, **↑ / ↓** để chọn, **Enter** để mở, **Esc** để đóng.
- Số commit đã nạp nằm trên đầu bảng History. Bấm biểu tượng nhánh cạnh kính lúp để đổi phạm vi. Chỉ Local Changes giữ số file ở thanh bên.
- Các ô tìm kiếm, popup, diff và khung commit dùng cùng chế độ sáng hoặc tối với phần còn lại của ứng dụng.

## Fetch nền trên thanh công cụ (v0.2.18)

- Khi Git thực sự kiểm tra upstream, ô giữa thanh công cụ giữ nguyên tên repo và hiện `Fetching · origin/main` ở dòng dưới. Rê chuột lên ô này để xem nhánh đích, giai đoạn và thời gian đã chạy. Bấm vào ô vẫn mở Quick Launch.
- Thanh tiến trình dùng phần trăm Git báo cho từng giai đoạn. Khi chưa có số liệu, thanh chuyển động nhẹ nếu **Reduce motion** đang tắt.
- Kết quả **Checked** (đã kiểm tra), **Updated** (nhánh theo dõi đã thay đổi) hoặc **Fetch failed** hiện ngắn rồi trả lại tên nhánh. Khi gặp lỗi, bấm **Fetch** để xem chi tiết hoặc đăng nhập lại. Nếu chủ động chạy lệnh Git khác, lệnh đó được ưu tiên.
- **Preferences → Check upstream** điều chỉnh khoảng cách giữa các lần kiểm tra. Chuyển tab trước khi đến hạn không làm phát sinh thêm lần Fetch.

## Điều khiển cửa sổ (v0.2.17)

Nút **Đóng (×)** sát góc trên bên phải và cao bằng thanh tiêu đề. Khi cửa sổ chưa phóng to, kéo ở mép phải ngay dưới nút Đóng để đổi kích thước theo đường chéo. Nếu một tab còn chạy lệnh Git, RedGit vẫn yêu cầu chờ hoặc dừng lệnh trước khi thoát.

## Quản lý repo và lịch sử (v0.2.16)

- Bấm **+** hoặc **Ctrl+T** để mở Repository Manager. Lọc theo tên hoặc đường dẫn, dùng **↑ / ↓** để chọn, **Enter** hoặc nhấn đúp để mở. Nếu repo đã mở, RedGit chuyển đến tab đó. **Ctrl+F** đưa con trỏ về ô tìm kiếm, **Esc** xóa bộ lọc.
- Chọn **Recent** để xem repo gần đây, **Pinned** để xem repo đã ghim, **Open** để xem các tab đang mở và **On disk** để xem những repo tìm thấy trên máy. Chuột phải vào một dòng để ghim, sao chép đường dẫn hoặc bỏ khỏi Recent. Bỏ khỏi Recent vẫn giữ nguyên thư mục trên máy.
- Chọn **All locations** để lọc theo thư mục. **Scan folder…** thêm một nơi tìm kiếm. Bấm dấu × cạnh thư mục đã thêm để bỏ khỏi danh sách quét. **F5** cập nhật danh sách và thông tin repo.
- Quét tự động giới hạn trong các thư mục dự án phổ biến, Desktop, Documents và vùng lân cận của repo gần đây. RedGit bỏ qua liên kết thư mục, thư mục phụ thuộc và dừng khi gặp một repo. Mỗi lần quét xét tối đa 6.000 thư mục. Chọn thư mục nhỏ hơn để tìm sâu hơn.
- Chọn repo để xem nhánh, thay đổi, lịch sử, tag và README trước khi mở. **Statistics** thống kê tác giả trong tối đa 100 commit gần nhất. Nhấn vào một dòng commit để sao chép SHA.
- Trong History, các đường nhánh bo cong và chừa khoảng trống cho nhãn cùng nội dung. Thanh bên hiển thị nhánh hiện tại trước, nhóm các nhánh remote theo tên remote và hiện nút **+** khi rê chuột vào tiêu đề nhóm.

## Stashes và Fetch (v0.2.15)

- Mở **Stashes** dưới **Tags** ở thanh bên trái. Chọn một dòng để chuyển sang **History**, cuộn tới nhãn `stash@{n}` và xem file đã lưu. Nếu commit gốc nằm ngoài phạm vi đang xem, stash được chọn có một dòng riêng ở đầu danh sách.
- **Ctrl+3** tới stash mới nhất. Nếu chưa có stash, phím này mở hộp thoại tạo stash. Ô **Filter** tìm theo tên, nhánh, mã SHA hoặc số stash.
- Chuột phải trên stash ở thanh bên hoặc đồ thị để **Apply**, **Rename**, **Save as Patch**, **Pop**, **Branch from stash** hoặc **Delete**. Phím **Delete** mở hộp thoại xác nhận. Đổi tên giữ nguyên nội dung và đưa stash lên đầu danh sách. Đổi tên stash trên cùng cần Git có hỗ trợ `git reflog write`.
- Kiểm tra upstream tự động không hiện chấm trên nút Fetch. Rê chuột lên **Fetch** để xem trạng thái. Khi bấm Fetch thủ công, tiến trình vẫn hiện ở giữa thanh công cụ.

## Menu và chuyển động (v0.2.14)

- Bấm File, View, Repository, Window hoặc Help để mở menu, rồi rê ngang để đổi mục mà không cần bấm lần nữa. Esc đóng menu. Khi không có menu nào đang mở, rê chuột không bật menu.
- Khi Pull thành công, RedGit giữ bộ lọc, vị trí cuộn và commit đang xem nếu commit đó vẫn còn trong danh sách. Nếu muốn chuyển về đầu nhánh, nhấn Ctrl+0. Các thay đổi liên tiếp của Git được gộp lại, chỉ tải lại lịch sử khi các ref thực sự thay đổi.
- Thời gian mở và thu hộp thoại được tách khỏi việc chạy lệnh. **Preferences → Reduce motion** tắt hiệu ứng.

## Lịch sử và tùy chọn (v0.2.13)

**History** mặc định hiển thị các commit có thể đến được từ HEAD và nhánh upstream đang theo dõi. Nhánh cục bộ cũ, tag cũ hoặc nhánh remote đã ngừng theo dõi có thể còn trên máy sau khi máy chủ viết lại lịch sử. Chúng không tự động thêm các dòng lịch sử riêng vào chế độ này. Khi detached, ứng dụng hiển thị thêm lịch sử nhánh local gợi ý quay lại nếu có.

- Bấm bộ chọn cạnh kính lúp để chuyển giữa **Current + upstream**, **HEAD only** và **All refs**. Chọn một nhánh hoặc tag ở thanh bên để chỉ xem lịch sử của nó. Số trên đầu bảng History là số commit đã nạp theo bộ lọc và giới hạn hiện tại.
- **All refs** gồm nhánh local, nhánh theo dõi remote và tag trên máy. Các ref khôi phục nội bộ được ẩn. Mỗi stash hiển thị bên cạnh commit gốc và không tính vào số commit. Đổi chế độ xem không xóa dữ liệu và không checkout.
- **Preferences** trên thanh tiêu đề mở thẳng trang tùy chọn. Nút **+** nằm sau tab cuối, luôn trong tầm nhìn khi có nhiều tab.

## Hiển thị và chuyển động (v0.2.12)

Các hộp thoại dùng chung kiểu hiển thị và hiệu ứng. Khi xác nhận Pull, Push hoặc Fetch, lệnh chạy ngay. Hộp thoại thu về giữa thanh công cụ, vùng thông tin mở rộng để hiển thị tiến trình và co lại sau khi xong. Dùng **Appearance → Reduce motion** để bỏ chuyển động. Windows 11 tự quyết định bo góc cửa sổ ở chế độ bình thường. Khi phóng to hoặc ghép cạnh, góc có thể vuông.

Khi làm mới cùng một file, RedGit giữ diff hiện tại cho đến khi có dữ liệu mới. Nếu nội dung không đổi, vùng chọn và vị trí cuộn được giữ lại. Trong lúc làm mới, hãy chờ dữ liệu mới trước khi áp dụng một hunk.

## Đồng bộ với remote (v0.2.11)

- **Detached HEAD** xuất hiện khi bạn đang xem một commit cũ thay vì đứng trên nhánh local. Chọn **Switch to main…** (hoặc nhánh bạn cần) và xác nhận Checkout. Khi detached, bấm Pull cũng mở hộp thoại Checkout trước.
- **Preferences → Check upstream** mặc định kiểm tra nhánh đang theo dõi sau khi mở tab, sau đó mỗi 5 phút. Chọn Off hoặc 2–60 phút. Chỉ chạy trên tab đang xem, từng lần một. RedGit không tự merge, reset, cập nhật tag hay sửa file. Di chuột lên Fetch để xem lần kiểm tra gần nhất. Nếu không thể xác thực ngầm, dùng Fetch để đăng nhập. Dùng Fetch thủ công để lấy các nhánh khác.
- **Pull → FF only** chỉ tiến nhánh khi không phân kỳ. **Merge** giữ lịch sử hai phía, **Rebase** phát lại commit local. Sau khi remote viết lại lịch sử, nếu muốn thay hẳn lịch sử local bằng nhánh đã chọn, dùng **Match remote**. Kiểm tra đúng đích rồi đánh dấu xác nhận và nhấn nút đỏ. Enter không tự xác nhận.
- Match remote yêu cầu worktree sạch. Hãy commit hoặc stash cả file chưa được theo dõi trước. RedGit fetch riêng nhánh đích, lưu HEAD cũ dưới `refs/redgit/backups/`, rồi chạy `git reset --keep` tới SHA vừa lấy. Không chạy clean hoặc hard reset. Các nhánh và tag khác vẫn tồn tại nên **All refs** vẫn có thể hiện lịch sử cũ. Dùng Ctrl+Shift+A để chỉ xem nhánh hiện tại.
- **Khôi phục** — Xem tên ref trong Tools → Git operations hoặc chạy `git for-each-ref refs/redgit/backups/`. Tạo nhánh từ ref cần giữ bằng `git branch recovered <tên-ref>`. Các ref dự phòng là dữ liệu local và không xuất hiện trong danh sách lịch sử mặc định.

## Cài đặt & Chạy

Cài [Git for Windows](https://git-scm.com/downloads/win) và kiểm tra `git --version` trong PowerShell. Với chức năng Git LFS, cài thêm Git LFS. Runtime C của Visual Studio đã được liên kết tĩnh nên `RedGit.exe` chạy ngay trên Windows mới cài.

- **MSI** — Chạy `RedGit-Rust-Setup-x64.msi` để cài riêng cho tài khoản Windows hiện tại. Mở **RedGit** trong Start Menu (tìm kiếm trên Windows bằng cả `red` lẫn `git` đều đề xuất). Bản mới tự nâng cấp đè lên bản cũ.
- **Portable** — Giải nén `RedGit-Rust-win-x64.zip` vào thư mục có quyền ghi, giữ thư mục `data` bên cạnh `RedGit.exe` rồi mở ứng dụng.
- **Dòng lệnh** — Chạy `RedGit.exe D:\path\to\repo` hoặc kéo thả thư mục repo vào cửa sổ. Hỗ trợ biến môi trường `REDGIT_GIT` (đường dẫn tuyệt đối tới `git.exe`) và `REDGIT_DATA` (thư mục cấu hình riêng).

Khi mở lần đầu, chọn **Open repository**, **Clone** hoặc **Initialize** (hoặc **Import from Fork** để nhập nhanh danh sách repo cục bộ).

## Tính năng nổi bật

- **Hiệu năng & Đồ họa native** — Vẽ giao diện trực tiếp bằng Rust + DirectX 12 (`wgpu`, fallback Vulkan/OpenGL), ưu tiên iGPU (`LowPower`), căn giữa màn hình khi khởi động, hỗ trợ tiếng Việt mượt với phông [Be Vietnam Pro](https://fonts.google.com/specimen/Be+Vietnam+Pro) nhúng sẵn.
- **Checkout nhanh thông minh** — Nhấn đúp vào commit cũ trong **History**: nếu working tree sạch sẽ thì checkout ngay lập tức; nếu đang có file sửa chưa commit hoặc nhiều nhánh trên cùng commit, hộp thoại Checkout tự mở kèm cảnh báo và tùy chọn tự động *stash & restore* an toàn.
- **Clone thông minh** — Chọn thư mục cha, tự gợi ý tên thư mục con theo URL, hiển thị trước đường dẫn đích và cảnh báo nếu thư mục đã có dữ liệu (hỗ trợ **Open existing repository** ngay trong hộp thoại).
- **Chọn nhánh nhanh trong hộp thoại** — Gõ lọc hoặc dùng phím ↑/↓ và Enter; **Pull** (Rebase / Merge / FF only / Match remote), **Push** (chọn nhánh local, remote, đích, upstream, tag, force-with-lease), **Fetch** (riêng từng nhánh hoặc tất cả remote, tag, prune).
- **Tiến trình Git theo từng tab** — Hộp thoại thu gọn vào thanh công cụ khi chạy, bấm để xem giai đoạn, tốc độ truyền, thời gian chạy và nút **Stop** dừng lệnh an toàn.
- **Local Changes & Giải quyết xung đột** — Chọn nhiều file/thư mục, stage/unstage từng hunk, tách ô **Commit title** (72 ký tự) và mô tả, tích hợp trình **Resolve conflicts** (UTF-8 tối đa 2 MiB) cùng **Use ours / Use theirs**.
- **Quản lý danh tính theo repo** — Bấm tên tài khoản ở góc phải để áp dụng danh tính tạm trong tab (**Use in tab**) hoặc gắn cố định theo repo (**Link** qua `gitvu.account`), tự khôi phục lịch sử tác giả từ reflog.
- **Cập nhật trực tiếp trong app** — Chọn **Help → Check for Updates** để kiểm tra bản phát hành mới nhất từ GitHub Releases, xác thực SHA-256, tự đóng app, cài đè MSI và tự mở lại bản mới.

## Phím tắt chính

| Phím | Thao tác |
| --- | --- |
| `Ctrl+O` / `Ctrl+L` | Mở repo |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | Local Changes, History, stash mới nhất |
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
