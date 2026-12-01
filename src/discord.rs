use crate::models::FullTicket;
use anyhow::{Context, Result};
use reqwest::{Client, StatusCode};
use serde::Deserialize;
use serde_json::json;
use std::time::Duration;
use tokio::time::sleep;
use tracing::warn;

#[derive(Deserialize)]
struct RateLimitBody {
    retry_after: Option<f64>,
}

pub async fn post_ticket_to_discord(
    client: &Client,
    webhook_url: &str,
    base_url: &str,
    ticket: &FullTicket,
    content: Option<&str>,
) -> Result<()> {
    let s = &ticket.summary;
    let ticket_no = s.display_number();
    let state = if !s.db.is_empty() { &s.db } else { "nj" };
    let detail_url = format!(
        "{}/SearchByStateTicketView?msgNo={}&revNo={}&state={}",
        base_url.trim_end_matches('/'),
        s.msg_no,
        s.rev_no,
        state
    );

    let cancelled = ticket.detail.as_ref().is_some_and(|d| d.cancelled);
    let detail_type = ticket.get_field("detail - type").unwrap_or_default();
    let is_emergency = s.emergency
        || s.tkt_type.to_uppercase().contains("EMERGENCY")
        || detail_type.to_uppercase().contains("EMERGENCY");
    let tkt_type = if !detail_type.is_empty() {
        detail_type.as_str()
    } else if s.tkt_type.is_empty() {
        "DIG REQUEST"
    } else {
        s.tkt_type.as_str()
    };

    let color: u32 = if cancelled {
        0x7F8C8D
    } else if is_emergency {
        0xE74C3C
    } else if tkt_type.eq_ignore_ascii_case("ROUTINE") {
        0x3498DB
    } else {
        0xF39C12
    };

    let mut title = format!("Ticket #{} (rev {}) — {}", ticket_no, s.rev_no, tkt_type);
    if cancelled {
        title.push_str(" [CANCELLED]");
    }

    let mut fields = Vec::new();
    let mut push_field = |name: &str, val: String, inline: bool| {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            fields.push(json!({
                "name": name,
                "value": truncate(trimmed, 1024),
                "inline": inline,
            }));
        }
    };

    let location_line = [
        s.addr1.trim(),
        s.addr3.trim(),
        s.city.trim(),
        s.county.trim(),
    ]
    .into_iter()
    .filter(|p| !p.is_empty())
    .collect::<Vec<_>>()
    .join(", ");

    push_field("Location", location_line, false);
    push_field("Company", s.company_name.clone(), true);

    let work_for = ticket
        .get_field("working_for")
        .or_else(|| ticket.get_field("work_done_for"))
        .unwrap_or_default();
    push_field("Working For", work_for, true);

    let type_of_work = ticket.get_field("type_of_work").unwrap_or_default();
    push_field("Type of Work", type_of_work, true);

    let depth = ticket.get_field("depth").unwrap_or_default();
    push_field("Depth", depth, true);

    let cross = ticket
        .get_field("nearest intersecting street")
        .unwrap_or_default();
    push_field("Nearest Cross Street", cross, true);

    if let Some(cross2) = ticket.get_field("second intersecting street") {
        push_field("Second Cross Street", cross2, true);
    }

    if let Some(duration) = ticket.get_field("duration") {
        push_field("Duration", duration, true);
    }

    if let Some(explosives) = ticket.get_field("explosives") {
        push_field("Explosives", explosives, true);
    }

    if let Some(marked) = ticket.get_field("area marked") {
        push_field("Area Marked", marked, true);
    }

    push_field("Call Date", s.tm_call_str.clone(), true);
    push_field("Rev Date", s.tm_rev.clone(), true);

    if let Some(start) = ticket.get_field("start date") {
        push_field("Start Date", start, true);
    }

    if let Some(remarks) = ticket
        .get_field("remarks")
        .or_else(|| ticket.get_field("location"))
    {
        push_field("Notes / Remarks", remarks, false);
    }

    if let Some(detail) = &ticket.detail {
        if !detail.notified_operators.is_empty() {
            let ops = detail
                .notified_operators
                .iter()
                .take(15)
                .map(|op| format!("• **{}** ({}) — {}", op.company, op.district, op.status))
                .collect::<Vec<_>>()
                .join("\n");
            let suffix = if detail.notified_operators.len() > 15 {
                format!("\n… +{} more", detail.notified_operators.len() - 15)
            } else {
                String::new()
            };
            push_field(
                &format!("Notified Operators ({})", detail.notified_operators.len()),
                format!("{ops}{suffix}"),
                false,
            );
        }
    }

    // Discord allows at most 25 fields per embed
    fields.truncate(25);

    let mut payload = json!({
        "username": "NJ Dig Scraper",
        "embeds": [{
            "title": truncate(&title, 256),
            "url": detail_url,
            "color": color,
            "fields": fields
        }]
    });
    if let Some(msg) = content.map(str::trim).filter(|m| !m.is_empty()) {
        payload["content"] = json!(truncate(msg, 2000));
    }

    for attempt in 1..=5 {
        let resp = client
            .post(webhook_url)
            .json(&payload)
            .send()
            .await
            .context("Failed to send Discord webhook request")?;

        if resp.status().is_success() {
            return Ok(());
        }

        if resp.status() == StatusCode::TOO_MANY_REQUESTS {
            let retry_after = resp
                .json::<RateLimitBody>()
                .await
                .ok()
                .and_then(|b| b.retry_after)
                .unwrap_or(2.0);
            warn!(
                "Discord rate limited (attempt {attempt}/5); sleeping {:.2}s",
                retry_after
            );
            sleep(Duration::from_secs_f64(retry_after.max(0.5))).await;
            continue;
        }

        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        anyhow::bail!("Discord webhook returned {status}: {body}");
    }

    anyhow::bail!("Exceeded Discord webhook retry attempts due to rate limiting");
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}
