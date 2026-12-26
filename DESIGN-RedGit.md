# Thiết kế RedGit Rust

## Từ bản Avalonia sang Rust

Phiên bản tham chiếu ở `e305981c` dựa trên SourceGit 2026.26. Bản Rust giữ bố cục RedGit, biểu tượng, phím tắt chính và cách lưu danh tính bằng include tương đối. Cấu hình Rust được tách khỏi dữ liệu trước đây, có trình nhập một chiều. Lịch sử Git vẫn giữ các phiên bản cũ.

Giao diện vẽ trực tiếp với egui/eframe, dùng glow và OpenGL trên Windows. GPU nhận dữ liệu hình học đã chuẩn bị từ CPU. Không có lớp web, IPC tới một tiến trình UI khác hoặc runtime .NET trong gói chạy. Git for Windows xử lý giao thức, cấu hình, index, hooks, xác thực và các lệnh sửa repo. Có thể đặt biến môi trường `REDGIT_GIT` khi cần một bản Git cụ thể. Mặc định, luồng đọc ưu tiên bản Git thực trong thư mục ucrt64 hoặc mingw64 của bản cài tìm thấy, luồng ghi dùng Git trên PATH.

Đã tham khảo cách giới hạn phạm vi danh tính và phân loại sự kiện trong [GitComet](https://github.com/Auto-Explore/GitComet/tree/af8dcda477bd7a5d468dc9da4f906a68531950d6). Mỗi tab của RedGit có trạng thái và tiến trình ghi riêng. Thông tin tài khoản tạm áp dụng qua các biến cấu hình Git của tiến trình con. Việc này giúp giữ tác giả gốc khi cherry-pick và amend.

## Mã nguồn

| Vùng | Trách nhiệm |
| --- | --- |
| `src/app.rs`, `src/app/` | Trạng thái tab, sự kiện, workspace, bảng lịch sử, file, xử lý xung đột, phím tắt và hộp thoại |
| `src/style.rs` | Phông Windows, palette, thanh chia, vùng bấm, hover và thiết lập chuyển động |
| `src/engine.rs` | Đọc status, refs, lịch sử, commit, tree, blame và diff. Dùng trường phân tách NUL cho đường dẫn |
| `src/worker.rs` | Năm luồng đọc, hợp nhất yêu cầu còn chờ, watcher, gửi kết quả và đánh thức UI |
| `src/actions/` | Tạo tham số có kiểu, chạy Git, theo dõi tiến trình, dừng, interactive rebase |
| `src/diff/`, `src/images.rs` | Lập chỉ mục dòng, ghép hai cột, highlight, chọn văn bản, patch từng hunk và ảnh trước/sau |
| `src/identity.rs`, `src/config.rs` | Tài khoản, khôi phục từ reflog, lưu workspace, thư mục portable, nhập cấu hình |

## Hiệu năng và chuyển động

Khi chọn commit, RedGit lấy metadata cùng danh sách file bằng một lần gọi Git. Chỉ tải nội dung file khi cần. Mỗi nhóm truy vấn có số thứ tự riêng cho từng tab. Yêu cầu còn chờ bị thay thế khi chọn mục mới. Lệnh đọc đang chạy có thể hoàn thành nhưng kết quả đã lỗi thời không được đưa vào UI.

Mỗi tab giữ tối đa 64 bản chi tiết commit nhỏ và 16 diff lịch sử dưới 256 KiB mỗi bản đầu vào. Sau khi chuột dừng trên một commit khoảng 85 ms, ứng dụng có thể đọc trước chi tiết và diff đầu. Không tái sử dụng cache lịch sử cho index và working tree. Watcher gộp sự kiện trong khoảng 240 ms. Các lệnh stage, unstage và thao tác hunk thông thường chỉ làm mới trạng thái file. Danh sách commit, file và dòng diff chỉ dựng phần đang hiển thị.

Để thêm hiệu ứng, dùng ID gắn với tab và phần tử, lấy tiến độ từ `ctx.animate_bool` như chỉ báo Changes trong `src/app/history.rs`, rồi vẽ bằng painter. Cập nhật lựa chọn ở lần nhận input, để chuyển động theo sau. Ưu tiên di chuyển nét vẽ hoặc đổi màu, giữ vùng nhận chuột ổn định. Dùng chung thời lượng trong `style::setup` để tôn trọng Reduce motion. Tránh vòng lặp render liên tục khi không có dữ liệu hoặc chuyển động.

## Kết quả thử cục bộ trên Windows x64

Một lượt chạy Release 0.2.0 với thin LTO, Git for Windows 2.56.1, Rust 1.100.1. Chạy lại bằng `cargo test --locked --release -- --nocapture`. Lượt này có 33 bài thử thư viện và 18 bài thử ứng dụng.

| Bài đo | Kết quả |
| --- | ---: |
| Chọn commit tới diff đầu, 8 lần chưa cache, trung vị | 51,04 ms |
| Chọn lại, 16 lần đã cache, trung vị | 0,88 ms |
| Dựng cây 12.478 thay đổi giả lập trong RAM, một lần | 1,03 ms |
| Chuyển tab tới khi tạo xong hình học, 20 lần, trung vị | 0,15 ms |
| Lập chỉ mục diff 32.000 dòng, 12 lần, trung vị | 2,87 ms |
| Working set bản 0.1.0 sau 650 ms, 3 lần mở repo RedGit | 84,7–84,9 MiB |
| File thực thi Release 0.2.0, không gồm Git | 8.754.176 byte |

Bài thử chuột trong `src/app/smoke.rs` tạo repo tạm 10 commit, mỗi commit sửa file cấu hình nhỏ. Nó gửi sự kiện con trỏ, chờ đúng revision và chuẩn bị hình học để vẽ. Không đo thời gian GPU, VSync hay màn hình thực. Bài đo đổi tab dùng một tab với dữ liệu giả lập và một tab repo tạm. Các số liệu này không so sánh trực tiếp với CaptureRenderedFrame của Avalonia. Working set đọc riêng trên EXE Windows khi mở checkout RedGit trong chế độ preview, không cộng các tiến trình Git con.

Có thể tạo ảnh trực tiếp từ ứng dụng bằng `RedGit.exe D:\RedGit --preview D:\path\preview.png diff` với thư mục đầu ra đã tồn tại. Các chế độ gồm `history`, `changes`, `diff`, `dark`, `image`, `pull`, `push`, `updates`. Chế độ này chạy với cấu hình mặc định rồi tự thoát.

## Tương tác trong bản 0.2

`src/app/compose.rs` tách tiêu đề và mô tả, giữ bản nháp theo tab. `src/app/progress.rs` hiển thị các giai đoạn do Git báo, thời gian và dữ liệu truyền. Luồng Git gộp cập nhật theo cửa sổ 40 ms. Hộp thoại trong `src/actions/dialog.rs` mở trong 268 ms, thu về tiến trình trong 312 ms hoặc trở về nút nguồn trong 196 ms khi hủy. Khi xác nhận, ứng dụng giải phóng hộp thoại và gửi lệnh ngay. Hình đang thu nhỏ không thể phát thêm lệnh.

Bài thử `push_from_toolbar_to_progress_uses_local_remote` tạo remote cục bộ và pre-push hook có độ trễ. Bài thử bấm nút Push, nhấn Enter, mở tiến trình rồi đối chiếu commit tại hai đầu. Bài này không gửi dữ liệu đến dịch vụ từ xa.

## Windows x64 0.2.1

Bản 0.2.1 giữ giao diện của 0.2.0 và liên kết tĩnh runtime MSVC. File thực thi đo cục bộ là 8.887.296 byte. Khi kiểm tra bằng dumpbin /dependents, danh sách import trực tiếp không còn VCRUNTIME140.dll. Gói Windows vẫn cần Git for Windows và driver đồ họa hỗ trợ OpenGL.

## Windows x64 0.2.2

Trình cập nhật đọc metadata của bản ổn định mới nhất trên GitHub qua HTTPS bằng curl của Windows. Việc kiểm tra và tải chạy trên luồng nền. Bản MSI chỉ nhận đúng tệp của kho phát hành, kiểm tra kích thước cùng SHA-256 trước khi gọi Windows Installer. Bản portable mở đường dẫn ZIP. Bản cài và cấu hình người dùng lưu riêng. Khi phát hành, GitHub Actions kiểm thử, đóng gói, xác nhận SHA-256 và đặt tag ổn định làm Latest.

## Windows x64 0.2.3

`src/actions/clone.rs` xác định đích một lần cho phần xem trước, lệnh Git và tab mở sau khi clone. Khi xác nhận, luồng nền kiểm tra thư mục đích, không thay đổi nội dung trên đĩa. Git tiếp tục kiểm tra đích khi bắt đầu lệnh. Ứng dụng không quét thư mục mỗi khung hình. Để xem giao diện Clone bằng dữ liệu mẫu, dùng `RedGit.exe D:\dev\exts --preview preview.png clone`.

`src/actions/options.rs` lọc nhánh theo remote và lấy upstream từ kết quả đọc refs của tab. `branch_picker.rs` chỉ vẽ những hàng đang thấy. Nút xác nhận lệnh tách biệt với thao tác Enter khi chọn nhánh. Hiệu ứng di chuyển theo đường cong và giữ vận tốc khi người dùng nhấn Enter hoặc Esc lúc hộp thoại đang mở.

## Kiểm tra tiếp

Cần thử repo thực có nhiều submodule, file LFS, nhiều nhánh, xác thực qua các dịch vụ từ xa, tiếp tục interactive rebase sau xung đột, DPI khác nhau và cài đặt trên Windows sạch. Bản Windows chưa ký mã, chỉ kiểm tra cập nhật khi người dùng yêu cầu. Xem README để biết giới hạn so với bản cũ.
