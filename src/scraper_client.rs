use crate::config::EffectiveFilters;
use crate::models::{
    HeadersAndCountyResponse, NotifiedOperator, TicketDetail, TicketSummary,
};
use anyhow::{Context, Result};
use reqwest::Client;
use scraper::{Html, Selector};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use tracing::{debug, warn};

const USER_AGENT: &str = "njdig-discord-rs/0.1";
const DETAIL_CONCURRENCY: usize = 8;

#[derive(Clone)]
pub struct IticClient {
    client: Client,
    base_url: String,
}

impl IticClient {
    pub fn new(base_url: &str, timeout_secs: u64) -> Result<Self> {
        let client = Client::builder()
            .cookie_store(true)
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(timeout_secs.max(5)))
            .build()
            .context("Failed to build HTTP client")?;
        Ok(Self {
            client,
            base_url: base_url.trim_end_matches('/').to_string(),
        })
    }

    /// Initialize session cookies by loading the search page.
    pub async fn init_session(&self, state: &str) -> Result<String> {
        let url = format!(
            "{}/ticketSearchAndStatus?db={}",
            self.base_url,
            state.to_uppercase()
        );
        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .with_context(|| format!("GET {url} failed"))?
            .error_for_status()
            .with_context(|| format!("Non-200 status from {url}"))?;
        let html = resp.text().await?;
        Ok(html)
    }

    pub async fn fetch_headers_and_county(&self, state: &str) -> Result<HeadersAndCountyResponse> {
        let url = format!("{}/retrieveHeadersAndCounty", self.base_url);
        let resp = self
            .client
            .get(&url)
            .query(&[("db", state)])
            .send()
            .await
            .with_context(|| format!("GET {url} failed"))?
            .error_for_status()?;
        let data: HeadersAndCountyResponse = resp
            .json()
            .await
            .context("Failed to decode retrieveHeadersAndCounty JSON")?;
        Ok(data)
    }

    pub async fn print_available_filters(&self, state: &str) -> Result<()> {
        let html = self.init_session(state).await?;
        let hc = self.fetch_headers_and_county(state).await?;

        println!("=== Available Filters for state='{}' ===", state);
        println!("\n-- Headers (--header / FILTER_HEADERS) --");
        for h in &hc.headers {
            println!("  {} => {}", h.value, h.description);
        }

        println!("\n-- Counties (--county / FILTER_COUNTIES) [multi-select] --");
        for c in &hc.county {
            println!("  {}", c.value);
        }

        let doc = Html::parse_document(&html);
        let sel_selector = Selector::parse("select").unwrap();
        let opt_selector = Selector::parse("option").unwrap();

        println!("\n-- Static <select> options on page --");
        for sel in doc.select(&sel_selector) {
            let id = sel.value().attr("id").unwrap_or("");
            let name = sel.value().attr("name").unwrap_or("");
            if matches!(id, "header" | "county" | "meetCounty") {
                continue;
            }
            let label = if !name.is_empty() { name } else { id };
            let mut opts = Vec::new();
            for opt in sel.select(&opt_selector) {
                let v = opt.value().attr("value").unwrap_or("");
                let t = opt.text().collect::<String>().trim().to_string();
                if !v.is_empty() || !t.is_empty() {
                    opts.push(format!("{v:?} ({t})"));
                }
            }
            if !opts.is_empty() {
                println!("  {label} (id={id}): {}", opts.join(", "));
            }
        }

        println!("\n-- Delivery Methods (--delivery-method / FILTER_DELIVERY_METHODS) [multi-select] --");
        println!("  phone, fax, web, ivr, xml, mobile");
        println!("\n-- Quarter Sections (--quarter / FILTER_QUARTERS) [multi-select] --");
        println!("  ne, nw, se, sw");
        println!("\n-- Text / Additional Filters (all repeatable / comma-separated for multi-select) --");
        for line in [
            "--ticket-number (FILTER_TICKET_NUMBERS)",
            "--attachment Y|N (FILTER_ATTACHMENT)",
            "--street-number / --dig-address (FILTER_STREET_NUMBERS)",
            "--street-name / --dig-street (FILTER_STREET_NAMES)",
            "--cross-street (FILTER_CROSS_STREETS)",
            "--city-place / --municipality / --city (FILTER_CITY_PLACES)",
            "--township (FILTER_TOWNSHIPS)",
            "--range (FILTER_RANGES)",
            "--sq / --section (FILTER_SQ)",
            "--location (FILTER_LOCATIONS)",
            "--remarks (FILTER_REMARKS)",
            "--contact-name (FILTER_CONTACT_NAMES)",
            "--caller-id (FILTER_CALLER_IDS)",
            "--company-name (FILTER_COMPANY_NAMES)",
            "--caller-phone (FILTER_CALLER_PHONES)",
            "--fax (FILTER_FAXES)",
            "--email (FILTER_EMAILS)",
            "--alt-name (FILTER_ALT_NAMES)",
            "--type-of-work (FILTER_TYPE_OF_WORK)",
            "--working-for / --work-done-for (FILTER_WORK_DONE_FOR)",
            "--duration (FILTER_DURATION)",
            "--duration-time (FILTER_DURATION_TIME)",
            "--depth (FILTER_DEPTHS)",
            "--explosives (FILTER_EXPLOSIVES)",
            "--right-of-way (FILTER_RIGHT_OF_WAY)",
            "--tunnel-bore (FILTER_TUNNEL_BORE)",
            "--area-marked (FILTER_AREA_MARKED)",
            "--trenchless (FILTER_TRENCHLESS)",
            "--plowing (FILTER_PLOWING)",
            "--backhoe (FILTER_BACKHOE)",
            "--other (FILTER_OTHER)",
            "--job-number (FILTER_JOB_NUMBERS)",
            "--won / --work-order-number (FILTER_WORK_ORDER_NUMBERS)",
            "--pn / --project-number (FILTER_PROJECT_NUMBERS)",
            "--edop / --extent (FILTER_EDOP)",
            "--md-subcontractor-company (FILTER_MD_SUB_COMPANIES)",
            "--md-subcontractor-name (FILTER_MD_SUB_NAMES)",
            "--md-subcontractor-email (FILTER_MD_SUB_EMAILS)",
            "--meet-project-title (FILTER_MEET_PROJECT_TITLES)",
            "--meet-street-number (FILTER_MEET_STREET_NUMBERS)",
            "--meet-street-name (FILTER_MEET_STREET_NAMES)",
            "--meet-cross-street (FILTER_MEET_CROSS_STREETS)",
            "--meet-city (FILTER_MEET_CITIES)",
            "--meet-county (FILTER_MEET_COUNTIES)",
            "--poly-points (FILTER_POLY_POINTS)",
            "--param key=value",
            "--local-filter field:substr|:=exact|:~regex (LOCAL_FILTERS)",
        ] {
            println!("  {line}");
        }

        Ok(())
    }

    /// Execute all expanded search queries and deduplicate results.
    pub async fn search_tickets(&self, filters: &EffectiveFilters) -> Result<Vec<TicketSummary>> {
        self.init_session(&filters.state).await?;
        let query_sets = filters.build_query_sets();
        debug!("Executing {} search query combination(s)", query_sets.len());

        let search_url = format!("{}/ticketSearchAndStatus2", self.base_url);
        let mut seen_keys: HashSet<String> = HashSet::new();
        let mut results: Vec<TicketSummary> = Vec::new();

        for (idx, params) in query_sets.iter().enumerate() {
            let resp = self
                .client
                .get(&search_url)
                .query(params)
                .send()
                .await
                .with_context(|| format!("Query #{} to {} failed", idx + 1, search_url))?
                .error_for_status()
                .with_context(|| format!("Non-200 status on query #{}", idx + 1))?;

            let batch: Vec<TicketSummary> = resp
                .json()
                .await
                .with_context(|| format!("Failed to parse JSON on query #{}", idx + 1))?;

            if let Some(first) = batch.first() {
                if first.full_count > 500 {
                    warn!(
                        "Query #{} returned fullCount={} (server caps at 500); consider narrowing filters or lookback_days",
                        idx + 1,
                        first.full_count
                    );
                }
            }

            for ticket in batch {
                let k = format!("{}:{}", ticket.msg_no, ticket.rev_no);
                if seen_keys.insert(k) {
                    results.push(ticket);
                }
            }
        }

        Ok(results)
    }

    pub async fn fetch_detail(&self, ticket: &TicketSummary) -> Result<TicketDetail> {
        let state = if !ticket.db.is_empty() {
            ticket.db.as_str()
        } else {
            "nj"
        };
        let url = format!("{}/SearchByStateTicketView", self.base_url);
        let resp = self
            .client
            .get(&url)
            .query(&[
                ("msgNo", ticket.msg_no.to_string()),
                ("revNo", ticket.rev_no.to_string()),
                ("state", state.to_string()),
            ])
            .send()
            .await
            .with_context(|| format!("Detail fetch failed for {}", ticket.msg_no))?
            .error_for_status()?;
        let html = resp.text().await?;
        Ok(parse_detail_html(&html))
    }

    pub async fn fetch_details_concurrent(
        &self,
        tickets: &[TicketSummary],
    ) -> Vec<Option<TicketDetail>> {
        let sem = Arc::new(Semaphore::new(DETAIL_CONCURRENCY));
        let mut handles = Vec::with_capacity(tickets.len());

        for t in tickets {
            let client = self.clone();
            let permit_sem = Arc::clone(&sem);
            let ticket = t.clone();
            handles.push(tokio::spawn(async move {
                let _permit = permit_sem.acquire().await.ok()?;
                match client.fetch_detail(&ticket).await {
                    Ok(detail) => Some(detail),
                    Err(err) => {
                        warn!("Detail fetch failed for {}: {err:#}", ticket.msg_no);
                        None
                    }
                }
            }));
        }

        let mut out = Vec::with_capacity(handles.len());
        for h in handles {
            out.push(h.await.ok().flatten());
        }
        out
    }
}

pub fn parse_detail_html(html: &str) -> TicketDetail {
    let doc = Html::parse_document(html);
    let mut detail = TicketDetail::default();

    let tr_sel = Selector::parse("tr").unwrap();
    let cell_sel = Selector::parse("th, td").unwrap();
    let label_sel = Selector::parse("label, strong, b").unwrap();
    let comment_row_sel = Selector::parse("div.row.comments").unwrap();
    let header_sel = Selector::parse("span.body-header-black").unwrap();
    let value_sel = Selector::parse("span.body-text-dark-grey").unwrap();

    // Parse Bootstrap .row.comments KV rows used by SearchByStateTicketView
    for row in doc.select(&comment_row_sel) {
        if let (Some(h), Some(v)) = (row.select(&header_sel).next(), row.select(&value_sel).next()) {
            let key = normalize_ws(&h.text().collect::<String>())
                .trim_end_matches(':')
                .to_string();
            let val = normalize_ws(&v.text().collect::<String>());
            if !key.is_empty() && !val.is_empty() {
                detail.fields.entry(key).or_insert(val);
            }
        }
    }

    // Parse table rows: notified operators (4 columns) and 2-col KV rows
    for tr in doc.select(&tr_sel) {
        let cols: Vec<String> = tr
            .select(&cell_sel)
            .map(|c| normalize_ws(&c.text().collect::<String>()))
            .collect();

        if cols.len() == 2 && !cols[0].is_empty() && !cols[1].is_empty() {
            let key = cols[0].trim_end_matches(':').to_string();
            detail.fields.entry(key).or_insert_with(|| cols[1].clone());
        } else if cols.len() == 4
            && !cols[0].eq_ignore_ascii_case("District")
            && !cols[0].is_empty()
            && !cols[1].is_empty()
            && cols[0].len() <= 16
        {
            detail.notified_operators.push(NotifiedOperator {
                district: cols[0].clone(),
                company: cols[1].clone(),
                phone: cols[2].clone(),
                status: cols[3].clone(),
            });
        }
    }

    // Parse label/div pairs (SearchByStateTicketView uses label + sibling/parent value)
    for lab in doc.select(&label_sel) {
        let key = normalize_ws(&lab.text().collect::<String>())
            .trim_end_matches(':')
            .to_string();
        if key.len() < 2 || key.len() > 64 {
            continue;
        }
        if let Some(parent) = lab.parent() {
            let parent_text = normalize_ws(&parent.children().filter_map(|c| {
                c.value().as_text().map(|t| t.text.as_ref())
            }).collect::<Vec<_>>().join(" "));
            if !parent_text.is_empty() && parent_text != key {
                detail.fields.entry(key.clone()).or_insert(parent_text);
                continue;
            }
        }
        if let Some(sib) = lab.next_sibling() {
            if let Some(el) = scraper::ElementRef::wrap(sib) {
                let val = normalize_ws(&el.text().collect::<String>());
                if !val.is_empty() && val != key {
                    detail.fields.entry(key).or_insert(val);
                }
            }
        }
    }

    let full_text = normalize_ws(&doc.root_element().text().collect::<String>());
    if full_text.contains("CANCELLED") {
        detail.cancelled = true;
    }
    if let Some(cb) = detail.fields.get("Canceled by") {
        detail.canceled_by = Some(cb.clone());
    }

    // Clean up noisy keys
    let mut cleaned: BTreeMap<String, String> = BTreeMap::new();
    for (k, v) in detail.fields {
        if !v.is_empty() && k != "Description" {
            cleaned.insert(k, v);
        }
    }
    detail.fields = cleaned;
    detail
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
