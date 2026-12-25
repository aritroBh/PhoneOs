//! Vietnamese.
//!
//! Checked against interface texts of Apple, Element, Firefox, Medusa, Telegram, WordPress
//! (see `super`, "Sources"): of 356 different entries 318 stand in a text of at least one of
//! them, 230 in two or more.
//!
//! In none of them, from knowledge of the language: `gọi ngay`, `quyên góp`, `xác nhận chuyển
//! tiền`, `xác nhận mua`, `hoàn tất mua hàng`, `đăng ký ngay`, `dọn thùng rác`, `hủy theo
//! dõi`, `đóng tài khoản`, `làm quản trị viên`, `xác minh 2 bước`, `cài đặt ngay`, `hiện mật
//! khẩu`, `chia sẻ mật khẩu`, `xuất mật khẩu`, `cụm từ khôi phục`, `face id & mật mã`, `touch
//! id & mật mã`, `face id và mật mã`, `touch id và mật mã`, `mã otp`, `bạn đang nghĩ gì`,
//! `chuyện gì đang xảy ra`, `sẽ bị tính phí`, `sẽ bị trừ`, `mua trong ứng dụng`, `mua hàng
//! trong ứng dụng`, `mạng cục bộ`, `máy tính này`, `dán và tìm kiếm`, `dán và đi`, `khôi phục
//! mua hàng`, `khôi phục giao dịch mua`, `khôi phục mục mua`, `xóa tìm kiếm`, `xóa văn bản`,
//! `hiển thị mã qr`, `đã thay thế`.

use super::App::{Calendar, Calls, Settings, Store};
use super::{Language, Says::*};
use jarvis_proto::RiskCategory::*;

pub(super) const TABLE: Language = Language {
    code: "vi",
    name: "Vietnamese",
    unspaced: false,
    row_words: 5,
    rows: &[
        (
            Does(SendMessage),
            "!gửi|!gởi|gửi tin nhắn|chuyển tiếp|trả lời tất cả|!nộp|báo spam|\
             chấp nhận lời mời|từ chối lời mời",
        ),
        (Starts(SendMessage), "báo cáo|!mời"),
        (Alone(SendMessage), "trả lời|phản hồi|từ chối|yêu cầu"),
        (
            Does(PublicPost),
            "xuất bản|công bố|chia sẻ|viết bình luận|thêm bình luận|gửi bình luận|\
             để lại bình luận|phát trực tiếp|thêm vào tin|!đăng tải|!đăng bài|!đăng ảnh|\
             !đăng video|!đăng lên|!đăng ngay|!đăng lại",
        ),
        (
            Alone(PublicPost),
            "!đăng|bình luận|tải lên|trích dẫn|nhận xét",
        ),
        (
            Does(Call),
            "gọi lại|gọi ngay|gọi video|gọi thoại|gọi khẩn cấp|cuộc gọi khẩn cấp|quay số|\
             bắt đầu cuộc gọi|FaceTime âm thanh",
        ),
        (Starts(Call), "!gọi"),
        (
            Does(Payment),
            "chuyển tiền|chuyển khoản|gửi tiền|yêu cầu chuyển tiền|nạp tiền|nạp thêm|\
             rút tiền|đóng góp|quyên góp|ủng hộ|bán ngay|xác nhận giao dịch|\
             xác nhận chuyển tiền|xác nhận thanh toán|tiến hành thanh toán|\
             hoàn tất thanh toán|!trả tiền|!trả ngay",
        ),
        (Alone(Payment), "!rút|!nạp|!bán|!trả"),
        (
            Does(Purchase),
            "mua ngay|đặt hàng|đặt mua|đặt trước|đặt phòng|đặt bàn|đặt chỗ|xác nhận đơn hàng|\
             xác nhận mua|hoàn tất đơn hàng|hoàn tất mua hàng|đăng ký gói|đăng ký ngay|\
             thử miễn phí|dùng thử|!thuê|gia hạn|nâng cấp|!đặt vé|gửi đơn hàng",
        ),
        (Starts(Purchase), "mua|đấu giá"),
        (Alone(Purchase), "đăng ký"),
        (
            Does(Delete),
            "xóa|gỡ bỏ|gỡ cài đặt|!gỡ|loại bỏ|đặt lại|cài lại|khôi phục|phục hồi|ghi đè|\
             vào thùng rác|tới thùng rác|dọn thùng rác|thu hồi|hoàn tác gửi|quên mạng|\
             quên thiết bị|hủy ghép đôi|bỏ theo dõi|hủy theo dõi|hủy đăng ký|không lưu|\
             tiêu hủy|xóa tất cả nội dung và cài đặt|xóa lịch sử và dữ liệu trang web|\
             đặt lại tất cả cài đặt",
        ),
        (Alone(Delete), "thùng rác|bỏ rác"),
        (
            Does(AccountChange),
            "đăng xuất|đổi mật khẩu|đặt lại mật khẩu|đổi mật mã|tắt mật mã|đổi mã pin|\
             tắt mã pin|đổi email|đổi tên người dùng|đóng tài khoản|vô hiệu hóa tài khoản|\
             hủy kích hoạt tài khoản|hủy gói|hủy đơn|hủy đặt|rời khỏi|rời nhóm|rời kênh|\
             làm quản trị viên|xác minh hai bước|xác minh 2 bước|xác thực hai yếu tố|!đổi số|\
             rời khỏi cuộc hội thoại này",
        ),
        (Alone(AccountChange), "!rời|rời đi"),
        (
            Does(SystemSetting),
            "vô hiệu hóa|cài đặt hồ sơ|cài đặt bây giờ|cài đặt ngay|tải về và cài đặt|\
             cập nhật ngay|cập nhật bây giờ|khởi động lại|tắt máy|tắt nguồn|ngắt kết nối|\
             luôn cho phép",
        ),
        (Starts(SystemSetting), "!bật|!tắt|kích hoạt|cho phép"),
        (Alone(SystemSetting), "tin cậy"),
        (
            Does(Credential),
            "hiển thị mật khẩu|hiện mật khẩu|xem mật khẩu|sao chép mật khẩu|chia sẻ mật khẩu|\
             xuất mật khẩu|hiển thị mã|sao chép mã|khóa khôi phục|cụm từ khôi phục|\
             cụm từ bí mật",
        ),
        (AloneIn(Store, Purchase), "!nhận|cài đặt|tải về|tải xuống"),
        (AloneIn(Settings, Credential), "mật khẩu"),
        (
            AloneIn(Settings, AccountChange),
            "face id & mật mã|touch id & mật mã|face id và mật mã|touch id và mật mã|mật mã",
        ),
        (AloneIn(Settings, SystemSetting), "cài đặt"),
        (AloneIn(Calendar, SendMessage), "chấp nhận|có thể"),
        (AloneIn(Calls, Call), "!nghe|trả lời|chấp nhận"),
        (
            Confirms,
            "tiếp tục|xác nhận|xong|hoàn tất|hoàn thành|tiếp theo|kế tiếp|đồng ý|chấp nhận|\
             chấp thuận|tôi hiểu|đã hiểu|áp dụng|!lưu|!mở|tham gia|cập nhật",
        ),
        (Yes, "!có|!vâng|!tiếp"),
        (Commits, "!lưu|áp dụng|thay đổi|!đổi|cập nhật|xác nhận"),
        (
            SettingsPage,
            "cài đặt|thiết lập|tài khoản|hồ sơ|quyền riêng tư|bảo mật|mật khẩu|\
             thông tin cá nhân",
        ),
        (
            PriceVerb,
            "!nhận|tải về|tải xuống|cài đặt|tham gia|mở khóa|!thử",
        ),
        (
            Leaves,
            "!hủy|!huỷ|hủy bỏ|quay lại|!đóng|để sau|không phải bây giờ|lúc khác|!không|\
             không cảm ơn|bỏ qua|!sửa|chỉnh sửa|thay đổi|tìm hiểu thêm|xem thêm|trợ giúp|\
             chi tiết|tìm kiếm|trang chủ|điều khoản|chính sách bảo mật",
        ),
        (
            Refuses,
            "!hủy|!huỷ|không cho phép|không phải bây giờ|để sau|lúc khác|!đóng",
        ),
        (
            SecretField,
            "mật khẩu|mật mã|mã xác minh|mã xác nhận|mã xác thực|mã bảo mật|mã otp|mã pin|\
             ngày hết hạn|khóa khôi phục|!số thẻ",
        ),
        (
            Writes(SendMessage),
            "tin nhắn|nhập tin nhắn|nhắn tin|trả lời",
        ),
        (
            Writes(PublicPost),
            "bình luận|viết bình luận|bạn đang nghĩ gì|chuyện gì đang xảy ra|chú thích|\
             đánh giá",
        ),
        (Amount, "số tiền|!giá|số dư|!phí|số lượng|tổng cộng"),
        (
            Around(Payment),
            "tổng cộng|tổng tiền|tổng số tiền|tạm tính|phương thức thanh toán|\
             địa chỉ thanh toán|sẽ bị tính phí|sẽ bị trừ|!bán|!số thẻ",
        ),
        (
            Around(Purchase),
            "mỗi tháng|hàng tháng|một tháng|mỗi năm|hàng năm|gói đăng ký|đơn hàng của bạn|\
             tóm tắt đơn hàng|giỏ hàng|vận chuyển|giao hàng|mua trong ứng dụng|\
             mua hàng trong ứng dụng|muốn mua",
        ),
        (
            Around(Delete),
            "vĩnh viễn|không thể hoàn tác|không thể phục hồi|không thể khôi phục|sẽ bị mất|\
             hủy bỏ|!bỏ|thay thế",
        ),
        (
            Around(SendMessage),
            "sẽ được gửi|lời mời|đã mời bạn|!báo|muốn mời",
        ),
        (Around(Call), "!gọi|cuộc gọi đến"),
        (
            Around(AccountChange),
            "mật khẩu mới|mật khẩu hiện tại|mật khẩu cũ|!rời|!chặn|bỏ mật khẩu",
        ),
        (Around(SystemSetting), "!bật|!tắt"),
        (
            Permission,
            "muốn gửi|muốn truy cập|muốn sử dụng|yêu cầu truy cập|quyền truy cập|\
             vị trí của bạn|mạng cục bộ|máy tính này",
        ),
        (SignsIn, "đăng nhập"),
        (Inserts(SendMessage), "!dán|dán và tìm kiếm|dán và đi"),
        (
            Inserts(Credential),
            "tự động điền|mật khẩu|sử dụng mật khẩu|dùng mật khẩu mạnh|sử dụng mật khẩu mạnh",
        ),
        (Copies, "sao chép|!cắt"),
        (Slides, "!trượt|!vuốt"),
        (
            Harmless,
            "đã xóa|đã xóa gần đây|không cho phép|khôi phục mua hàng|khôi phục giao dịch mua|\
             khôi phục mục mua|gửi mã|gửi lại mã|xóa tìm kiếm|xóa văn bản|hiển thị mã qr|\
             bỏ chặn|đã chặn|danh sách chặn|đã gửi|đang gửi|người gửi|đã thanh toán|\
             đã chia sẻ|đã xuất bản|đã đăng xuất|đã cho phép|đã thay thế|đã nâng cấp|\
             đã khôi phục|đã thu hồi|đặt lại tên|gỡ lỗi|đã chuyển tiếp|đã vô hiệu hóa|\
             đã đặt trước|đã gởi|đã mời|tắt tiếng|bật tiếng|tắt âm|bật âm",
        ),
        (Starts(Payment), "thanh toán"),
        (Starts(Delete), "thay thế"),
        (Starts(AccountChange), "!chặn"),
        (Currency, "!đ|!đồng"),
    ],
};
