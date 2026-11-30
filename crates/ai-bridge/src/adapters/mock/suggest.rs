//! Heuristic field suggestion for the mock provider.

use super::*;

pub(super) fn heuristic_source_ids(prompt: &str) -> Vec<String> {
    let Some((description, groups)) = prompt.split_once("\nNhóm Facebook có sẵn (JSON):\n")
    else {
        return Vec::new();
    };
    let description = fold_vi(
        description
            .split("Nghề của người dùng:")
            .next()
            .unwrap_or(description),
    );
    let sources: Vec<crate::types::RadarSourceCandidate> =
        serde_json::from_str(groups).unwrap_or_default();
    let topics = [
        "can ho",
        "chung cu",
        "thue nha",
        "bat dong san",
        "tim tho",
        "dien nuoc",
        "sua",
        "oto",
        "xe cu",
        "tuyen dung",
    ];
    let description_tokens: Vec<String> = description
        .split(|c: char| !c.is_alphanumeric())
        .filter(|token| token.chars().count() >= 5 && !GENERIC_TOKENS.contains(token))
        .map(str::to_owned)
        .collect();
    sources
        .into_iter()
        .filter(|source| {
            let name = fold_vi(&source.name);
            topics
                .iter()
                .any(|topic| description.contains(topic) && name.contains(topic))
                || description_tokens
                    .iter()
                    .any(|token| name.contains(token.as_str()))
        })
        .take(3)
        .map(|source| source.id)
        .collect()
}

/// Words too common in Vietnamese group names to prove a topic match.
const GENERIC_TOKENS: &[&str] = &[
    "khach", "nguoi", "nhom", "group", "cong", "dong", "viet", "chinh", "mua", "ban", "thue",
];

pub(super) fn heuristic_suggest_fields(prompt: &str) -> Value {
    let desc_section = prompt
        .split("Nghề của người dùng:")
        .next()
        .unwrap_or(prompt);
    let folded = fold_vi(desc_section);

    let demand_cue = [
        "can thue",
        "can mua",
        "can tim",
        "tim thue",
        "tim mua",
        "khach thue",
        "khach can",
        "nguoi can",
        "can xe",
        "can tho",
        "can nguoi",
    ]
    .iter()
    .any(|cue| folded.contains(cue));
    let supply_cue = [
        "chinh chu",
        "cho thue",
        "tin ban",
        "can ban",
        "nhuong",
        "nguoi tim viec",
        "co xe trong",
    ]
    .iter()
    .any(|cue| folded.contains(cue));
    // A brief such as "tim xe" or "tim hang" does not say who the post author is.
    let transport_pair = folded.contains("ghep hang")
        || folded.contains("can xe / co xe")
        || ((folded.contains(" xe") || folded.contains("hang")) && !demand_cue && !supply_cue);
    let side_ambiguous = transport_pair || (demand_cue && supply_cue);
    let want_intent = if side_ambiguous {
        "any"
    } else if supply_cue {
        "supply"
    } else {
        "demand"
    };
    let wants_peers = ["doi tac", "cung nghe", "hop tac", "ket noi"]
        .iter()
        .any(|cue| folded.contains(cue));
    let exclude_peers = if side_ambiguous || wants_peers {
        json!(false)
    } else {
        Value::Null
    };
    let mut assumptions = Vec::new();
    if wants_peers {
        assumptions.push("Giữ cả bài của người cùng nghề vì bạn muốn kết nối hoặc hợp tác với họ.");
    }
    let mut clarifying = Vec::new();
    if side_ambiguous {
        clarifying.push(
            "Bạn muốn tìm bài của người đang cần hay người đang cung cấp (ví dụ tìm xe hay tìm hàng)?",
        );
    }
    let mut output = heuristic_suggest_fields_base(desc_section, &folded, want_intent);
    let (suggested_profession, suggested_ttl_hours, suggested_notify_mode) =
        infer_trade_hints(&folded);
    output["suggested_user_profession"] = json!(suggested_profession);
    output["suggested_lead_ttl_hours"] = json!(suggested_ttl_hours);
    output["suggested_notify_mode"] = json!(suggested_notify_mode);
    output["side_ambiguous"] = json!(side_ambiguous);
    output["assumptions"] = json!(assumptions);
    if !exclude_peers.is_null() {
        output["exclude_peers"] = exclude_peers;
    }
    if !clarifying.is_empty() {
        let mut questions = clarifying.into_iter().map(Value::from).collect::<Vec<_>>();
        if let Some(existing) = output["clarifying_questions"].as_array() {
            questions.extend(existing.iter().cloned());
        }
        questions.truncate(2);
        output["clarifying_questions"] = Value::Array(questions);
    }
    output
}

fn infer_trade_hints(folded: &str) -> (&'static str, u32, &'static str) {
    let is_repair = folded.contains("tim tho")
        || folded.contains("can tho")
        || folded.contains("sua ")
        || folded.contains("dien nuoc")
        || folded.contains("dien lanh")
        || folded.contains("may lanh")
        || folded.contains("dieu hoa");
    if is_repair {
        let prof = if folded.contains("dien lanh")
            || folded.contains("may lanh")
            || folded.contains("dieu hoa")
        {
            "thợ sửa điện lạnh"
        } else {
            "thợ sửa chữa / dịch vụ"
        };
        return (prof, 24, "instant");
    }

    let is_transport = folded.contains("xe tai")
        || folded.contains("van tai")
        || folded.contains("ghep hang")
        || folded.contains("gui hang")
        || folded.contains("chuyen nha")
        || folded.contains("don nha")
        || folded.contains("tim xe")
        || folded.contains("can xe")
        || folded.contains("hang cho")
        || folded.contains("cho hang");
    if is_transport {
        return ("nhà xe / điều phối vận tải", 24, "instant");
    }

    let is_used_car = folded.contains("xe cu")
        || folded.contains("o to")
        || folded.contains("oto")
        || folded.contains("xe may")
        || folded.contains("thu mua xe")
        || folded.contains("mua ban xe")
        || folded.contains("ban xe")
        || folded.contains("mua xe");
    if is_used_car {
        return ("người thu mua xe cũ", 48, "instant");
    }

    let is_hiring = folded.contains("tuyen dung")
        || folded.contains("tuyen nhan vien")
        || folded.contains("tim viec")
        || folded.contains("viec lam")
        || folded.contains("ung vien")
        || folded.contains("nhan su")
        || folded.contains("tuyen ctv");
    if is_hiring {
        return ("nhà tuyển dụng", 336, "digest");
    }

    let is_order = folded.contains("order")
        || folded.contains("gom don")
        || folded.contains("mua ho")
        || folded.contains("hang xach tay")
        || folded.contains("nguon hang")
        || folded.contains("tim si");
    if is_order {
        return ("người nhận order / bán hàng online", 48, "instant");
    }

    let is_bds = folded.contains("can ho")
        || folded.contains("chung cu")
        || folded.contains("thue nha")
        || folded.contains("can thue")
        || folded.contains("phong ngu")
        || folded.contains("bat dong san")
        || folded.contains("van phong")
        || folded.contains("nha tro")
        || folded.contains("mat bang");
    if is_bds {
        return ("môi giới bất động sản", 168, "instant");
    }

    ("người kinh doanh / dịch vụ", 72, "instant")
}

fn heuristic_suggest_fields_base(desc_section: &str, folded: &str, want_intent: &str) -> Value {
    let is_bds = folded.contains("can ho")
        || folded.contains("chung cu")
        || folded.contains("thue nha")
        || folded.contains("can thue")
        || folded.contains("phong ngu")
        || folded.contains("bat dong san");
    let is_repair =
        folded.contains("tim tho") || folded.contains("sua ") || folded.contains("dien nuoc");

    if is_repair {
        json!({
            "suggested_name": "Khách tìm thợ sửa chữa nhà cửa",
            "want_intent": want_intent,
            "fields": [
                {
                    "key": "service_type",
                    "label": "Loại công việc",
                    "type": "text",
                    "description": "Hạng mục sửa chữa hoặc lắp đặt khách đang cần",
                    "required": true,
                    "options": null
                },
                {
                    "key": "location",
                    "label": "Khu vực",
                    "type": "location",
                    "description": "Quận/huyện hoặc địa chỉ khách cần thợ tới",
                    "required": false,
                    "options": null
                },
                {
                    "key": "urgent",
                    "label": "Cần gấp",
                    "type": "boolean",
                    "description": "Khách có cần xử lý ngay trong ngày không",
                    "required": false,
                    "options": null
                },
                {
                    "key": "phone",
                    "label": "Số điện thoại",
                    "type": "phone",
                    "description": "Số điện thoại liên hệ của khách",
                    "required": false,
                    "options": null
                }
            ],
            "hard_filters": [],
            "clarifying_questions": [],
            "prefilter_hint": {
                "any": ["tim tho", "can tho", "ai biet tho", "sua chua"],
                "none": ["nhan sua chua", "doi tho chuyen"]
            }
        })
    } else if is_bds {
        let mut hard_filters = Vec::new();
        if let Some((_, money_val)) = extract_vn_money(desc_section) {
            if folded.contains("duoi ") || folded.contains("toi da") {
                if let Some(max_v) = money_val.get("max").and_then(Value::as_f64) {
                    hard_filters.push(json!({
                        "field": "price",
                        "op": if folded.contains("duoi ") { "lt" } else { "lte" },
                        "value": max_v,
                        "when_missing": "fail"
                    }));
                }
            }
        }

        json!({
            "suggested_name": "Khách cần thuê căn hộ theo khu vực",
            "want_intent": want_intent,
            "fields": [
                {
                    "key": "location",
                    "label": "Khu vực",
                    "type": "location",
                    "description": "Quận, phường hoặc khu vực khách muốn thuê",
                    "required": true,
                    "options": null
                },
                {
                    "key": "price",
                    "label": "Ngân sách",
                    "type": "money",
                    "description": "Mức giá thuê khách mong muốn",
                    "required": false,
                    "options": null
                },
                {
                    "key": "bedrooms",
                    "label": "Số phòng ngủ",
                    "type": "number",
                    "description": "Số phòng ngủ yêu cầu",
                    "required": false,
                    "options": null
                },
                {
                    "key": "area",
                    "label": "Diện tích",
                    "type": "range",
                    "description": "Khoảng diện tích (m2)",
                    "required": false,
                    "options": null
                },
                {
                    "key": "phone",
                    "label": "Số điện thoại",
                    "type": "phone",
                    "description": "Số điện thoại liên hệ trong bài",
                    "required": false,
                    "options": null
                }
            ],
            "hard_filters": hard_filters,
            "clarifying_questions": [
                "Bạn có muốn nhận cả các bài khách chưa ghi rõ mức ngân sách không?"
            ],
            "prefilter_hint": {
                "any": ["can thue", "tim thue", "tim can ho", "tim phong"],
                "none": ["chinh chu cho thue", "tuyen nhan vien kinh doanh"]
            }
        })
    } else {
        json!({
            "suggested_name": "Radar theo dõi tin khách hàng",
            "want_intent": want_intent,
            "fields": [
                {
                    "key": "topic",
                    "label": "Nhu cầu chính",
                    "type": "text",
                    "description": "Sản phẩm hoặc dịch vụ được nhắc tới trong bài",
                    "required": true,
                    "options": null
                },
                {
                    "key": "price",
                    "label": "Ngân sách / Giá",
                    "type": "money",
                    "description": "Số tiền nêu trong bài",
                    "required": false,
                    "options": null
                },
                {
                    "key": "location",
                    "label": "Khu vực",
                    "type": "location",
                    "description": "Địa điểm giao dịch",
                    "required": false,
                    "options": null
                },
                {
                    "key": "phone",
                    "label": "Số điện thoại",
                    "type": "phone",
                    "description": "Số điện thoại liên hệ",
                    "required": false,
                    "options": null
                }
            ],
            "hard_filters": [],
            "clarifying_questions": [
                "Bạn muốn lọc theo khu vực tỉnh/thành cụ thể nào không?"
            ],
            "prefilter_hint": {
                "any": [],
                "none": ["tuyen ctv", "viec lam tai nha"]
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{
        suggest_fields_schema, validate_json_schema, validate_suggest_fields_output,
    };

    #[test]
    fn heuristic_suggest_fields_populates_trade_hints_for_vietnamese_domains() {
        let schema = suggest_fields_schema();
        let cases = [
            (
                "Tìm khách cần thuê căn hộ 2 phòng ngủ ở Tân Phú",
                "môi giới bất động sản",
                168,
                "instant",
            ),
            (
                "Tìm thợ sửa máy lạnh gấp ở Bình Thạnh",
                "thợ sửa điện lạnh",
                24,
                "instant",
            ),
            (
                "Tìm người bán xe cũ Mazda 3 chính chủ",
                "người thu mua xe cũ",
                48,
                "instant",
            ),
            (
                "Tuyển dụng nhân viên kinh doanh tại Hà Nội",
                "nhà tuyển dụng",
                336,
                "digest",
            ),
            (
                "Tìm xe tải hoặc tìm hàng chở khu vực Quận 7",
                "nhà xe / điều phối vận tải",
                24,
                "instant",
            ),
            (
                "Tìm khách order hàng Nhật gom đơn cuối tuần",
                "người nhận order / bán hàng online",
                48,
                "instant",
            ),
        ];

        for (brief, expected_prof, expected_ttl, expected_mode) in cases {
            let prompt = format!("Mô tả nhu cầu của người dùng:\n{brief}\n\nNghề của người dùng: không nêu\nNgôn ngữ gợi ý: vi\n");
            let out = heuristic_suggest_fields(&prompt);
            validate_json_schema(&schema, &out).unwrap();
            let parsed = validate_suggest_fields_output(&out).unwrap();
            assert_eq!(
                parsed.suggested_user_profession.as_deref(),
                Some(expected_prof),
                "brief: {brief}"
            );
            assert_eq!(
                parsed.suggested_lead_ttl_hours,
                Some(expected_ttl),
                "brief: {brief}"
            );
            assert_eq!(
                parsed.suggested_notify_mode.as_deref(),
                Some(expected_mode),
                "brief: {brief}"
            );
        }
    }
}
