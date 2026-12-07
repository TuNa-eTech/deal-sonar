// Turns raw AI Bridge errors into words a user can act on.

export interface FriendlyAiError {
  title: string;
  hint: string;
  /** The raw message, worth showing only when it adds something. */
  detail: string | null;
}

const RULES: Array<{ match: RegExp; title: string; hint: string }> = [
  {
    match: /quá thời gian chờ|timed? ?out/i,
    title: "AI phản hồi quá lâu",
    hint: "Dịch vụ AI hoặc mạng đang chậm. Bấm «Thử lại», thường lần sau sẽ được.",
  },
  {
    match: /giới hạn hạn mức|rate.?limit/i,
    title: "Dịch vụ AI đang giới hạn lượt dùng",
    hint: "Hãy đợi khoảng một phút rồi bấm «Thử lại».",
  },
  {
    match: /chưa đăng nhập|hết hạn/i,
    title: "CLI AI chưa đăng nhập",
    hint: "Đăng nhập lại CLI AI trên máy (xem Cài đặt → AI), rồi bấm «Thử lại».",
  },
  {
    match: /chưa được cài đặt/i,
    title: "Chưa cài CLI AI trên máy",
    hint: "Cài và chọn một CLI AI trong Cài đặt → AI, rồi bấm «Thử lại».",
  },
  {
    match: /không hỗ trợ các cờ bảo mật/i,
    title: "Phiên bản CLI AI quá cũ",
    hint: "Cập nhật CLI AI lên bản mới nhất, rồi bấm «Thử lại».",
  },
  {
    match: /không hợp lệ theo schema/i,
    title: "AI trả về kết quả không đọc được",
    hint: "DealSonar đã tự thử lại một lần. Bấm «Thử lại», hoặc viết mô tả cụ thể hơn.",
  },
  {
    match: /từ chối xử lý/i,
    title: "AI từ chối xử lý mô tả này",
    hint: "Hãy diễn đạt lại mô tả rồi thử lại.",
  },
  {
    match: /kết thúc với mã lỗi/i,
    title: "Tiến trình AI bị gián đoạn",
    hint: "DealSonar đã tự thử lại một lần. Bấm «Thử lại» sau vài giây.",
  },
];

export function describeAiError(message: string): FriendlyAiError {
  const rule = RULES.find((r) => r.match.test(message));
  if (!rule) {
    return {
      title: "Chưa hoàn tất được bước này",
      hint: "Bấm «Thử lại». Nếu lỗi lặp lại, hãy kiểm tra trạng thái AI trong Cài đặt.",
      detail: message,
    };
  }
  return { title: rule.title, hint: rule.hint, detail: message };
}
