use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TicketSummary {
    pub msg_no: i64,
    pub rev_no: i64,
    #[serde(default)]
    pub display_message_number: String,
    #[serde(default)]
    pub tkt_type: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub db: String,
    #[serde(default)]
    pub county: String,
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub addr1: String,
    #[serde(default)]
    pub addr3: String,
    #[serde(default)]
    pub street_address3: String,
    #[serde(default)]
    pub company_name: String,
    #[serde(default)]
    pub cont_name: String,
    #[serde(default)]
    pub type_work: String,
    #[serde(default)]
    pub type_of_work: String,
    #[serde(default)]
    pub work_done_for: String,
    #[serde(default)]
    pub depth: String,
    #[serde(default)]
    pub duration: String,
    #[serde(default)]
    pub explosives: String,
    #[serde(default)]
    pub right_of_way: String,
    #[serde(default)]
    pub tm_call_str: String,
    #[serde(default)]
    pub tm_begin_work: String,
    #[serde(default)]
    pub tm_rev: String,
    #[serde(default)]
    pub emergency: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub full_count: i64,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl TicketSummary {
    pub fn dedup_key(&self, track_revisions: bool) -> String {
        if track_revisions {
            format!("{}:{}", self.msg_no, self.rev_no)
        } else {
            self.msg_no.to_string()
        }
    }

    pub fn display_number(&self) -> String {
        if !self.display_message_number.is_empty() {
            self.display_message_number.clone()
        } else {
            self.msg_no.to_string()
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NotifiedOperator {
    pub district: String,
    pub company: String,
    pub phone: String,
    pub status: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TicketDetail {
    pub fields: BTreeMap<String, String>,
    pub notified_operators: Vec<NotifiedOperator>,
    pub cancelled: bool,
    pub canceled_by: Option<String>,
}

#[derive(Debug, Clone)]
pub struct FullTicket {
    pub summary: TicketSummary,
    pub detail: Option<TicketDetail>,
}

impl FullTicket {
    /// Lookup a field value case-insensitively across summary fields, extra JSON fields,
    /// and detail page fields (supporting `"Detail - <Key>"` or `"<Key>"`).
    pub fn get_field(&self, field_lower: &str) -> Option<String> {
        let s = &self.summary;
        let direct = match field_lower {
            "msgno" | "msg_no" | "ticket" | "ticket_no" | "ticketno" => {
                Some(s.display_number())
            }
            "revno" | "rev_no" => Some(s.rev_no.to_string()),
            "tkttype" | "tkt_type" | "type" => Some(s.tkt_type.clone()),
            "state" | "db" => Some(s.db.clone()),
            "county" => Some(s.county.clone()),
            "city" | "municipality" => Some(s.city.clone()),
            "addr1" | "street_no" | "dig_address" => Some(s.addr1.clone()),
            "addr3" | "street" | "dig_street" => Some(s.addr3.clone()),
            "company" | "companyname" | "company_name" => Some(s.company_name.clone()),
            "contact" | "contname" | "cont_name" => Some(s.cont_name.clone()),
            "typeofwork" | "type_of_work" | "typework" | "type_work" => {
                let v = if !s.type_of_work.is_empty() {
                    &s.type_of_work
                } else {
                    &s.type_work
                };
                Some(v.clone())
            }
            "workdonefor" | "work_done_for" | "working_for" => Some(s.work_done_for.clone()),
            "depth" => Some(s.depth.clone()),
            "duration" => Some(s.duration.clone()),
            "explosives" => Some(s.explosives.clone()),
            "rightofway" | "right_of_way" => Some(s.right_of_way.clone()),
            "tmcallstr" | "call_date" => Some(s.tm_call_str.clone()),
            "tmrev" | "rev_date" => Some(s.tm_rev.clone()),
            "tmbeginwork" | "begin_work" => Some(s.tm_begin_work.clone()),
            "emergency" => Some(s.emergency.to_string()),
            _ => None,
        };
        if let Some(v) = direct {
            if !v.is_empty() {
                return Some(v);
            }
        }

        for (k, v) in &s.extra {
            if k.to_lowercase() == field_lower {
                let text = match v {
                    serde_json::Value::String(st) => st.clone(),
                    serde_json::Value::Null => String::new(),
                    other => other.to_string(),
                };
                if !text.is_empty() {
                    return Some(text);
                }
            }
        }

        if let Some(detail) = &self.detail {
            if field_lower == "notified_operators" || field_lower == "detail - notified operators" {
                let joined = detail
                    .notified_operators
                    .iter()
                    .map(|op| format!("{} {} ({})", op.district, op.company, op.status))
                    .collect::<Vec<_>>()
                    .join("; ");
                if !joined.is_empty() {
                    return Some(joined);
                }
            }
            if field_lower == "cancelled" || field_lower == "canceled" {
                return Some(detail.cancelled.to_string());
            }
            let stripped = field_lower.strip_prefix("detail - ").unwrap_or(field_lower);
            let stripped_norm = stripped.replace('_', " ");
            let field_norm = field_lower.replace('_', " ");
            for (k, v) in &detail.fields {
                let k_norm = k.to_lowercase().replace('_', " ");
                if k_norm == stripped_norm || k_norm == field_norm {
                    return Some(v.clone());
                }
            }
        }

        None
    }

    /// Concatenate all summary, extra, and detail fields into a single searchable string.
    pub fn searchable_text(&self) -> String {
        let s = &self.summary;
        let mut parts: Vec<String> = vec![
            s.display_number(),
            s.rev_no.to_string(),
            s.tkt_type.clone(),
            s.db.clone(),
            s.county.clone(),
            s.city.clone(),
            s.addr1.clone(),
            s.addr3.clone(),
            s.company_name.clone(),
            s.cont_name.clone(),
            s.type_of_work.clone(),
            s.type_work.clone(),
            s.work_done_for.clone(),
            s.depth.clone(),
            s.duration.clone(),
            s.explosives.clone(),
            s.right_of_way.clone(),
            s.tm_call_str.clone(),
            s.tm_rev.clone(),
            s.tm_begin_work.clone(),
        ];

        for v in s.extra.values() {
            match v {
                serde_json::Value::String(st) if !st.is_empty() => parts.push(st.clone()),
                serde_json::Value::Null => {}
                other => parts.push(other.to_string()),
            }
        }

        if let Some(detail) = &self.detail {
            for v in detail.fields.values() {
                if !v.is_empty() {
                    parts.push(v.clone());
                }
            }
            for op in &detail.notified_operators {
                parts.push(format!("{} {} {} {}", op.district, op.company, op.phone, op.status));
            }
            if let Some(cb) = &detail.canceled_by {
                parts.push(cb.clone());
            }
        }

        parts
            .into_iter()
            .filter(|p| !p.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct HeaderOption {
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CountyOption {
    #[serde(default)]
    pub value: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HeadersAndCountyResponse {
    #[serde(default)]
    pub headers: Vec<HeaderOption>,
    #[serde(default)]
    pub county: Vec<CountyOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeenEntry {
    pub forwarded_at: i64,
    pub ticket_number: String,
    pub county: String,
    pub city: String,
    pub company: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct SeenStore {
    pub tickets: HashMap<String, SeenEntry>,
}
