use anyhow::{Context, Result};
use chrono::{Duration, Utc};
use chrono_tz::America::New_York;
use clap::Parser;
use regex::{Regex, RegexBuilder};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

#[derive(Parser, Debug, Clone)]
#[command(
    name = "njdig-discord-rs",
    version,
    about = "Scrape nj.itic.occinc.com dig requests and post new matches to a Discord webhook"
)]
pub struct Cli {
    /// Base URL of the ITIC ticket search application
    #[arg(
        long,
        env = "ITIC_BASE_URL",
        default_value = "https://nj.itic.occinc.com"
    )]
    pub base_url: String,

    /// Discord webhook URL (required unless --list-filters or --dry-run is set)
    #[arg(long, env = "DISCORD_WEBHOOK_URL")]
    pub webhook_url: Option<String>,

    /// Optional TOML config file path
    #[arg(long, env = "CONFIG_FILE")]
    pub config: Option<PathBuf>,

    /// State / database code (e.g. nj, ny, dc, de, pa, emd, wmd)
    #[arg(long, env = "STATE", default_value = "nj")]
    pub state: String,

    /// Poll interval in seconds
    #[arg(long, env = "SCRAPE_INTERVAL", default_value_t = 300)]
    pub interval: u64,

    /// HTTP request timeout in seconds
    #[arg(long, env = "REQUEST_TIMEOUT", default_value_t = 30)]
    pub timeout: u64,

    /// Path to JSON file persisting seen ticket IDs
    #[arg(long, env = "SEEN_FILE", default_value = "seen_tickets.json")]
    pub seen_file: PathBuf,

    /// Days to retain seen ticket IDs before pruning (0 = keep forever)
    #[arg(long, env = "SEEN_RETENTION_DAYS", default_value_t = 30)]
    pub seen_retention_days: i64,

    /// Rolling lookback days when --from-date / --to-date are not set (0 = today only)
    #[arg(long, env = "LOOKBACK_DAYS", default_value_t = 1)]
    pub lookback_days: i64,

    /// Explicit start date (MM/DD/YY)
    #[arg(long, env = "FROM_DATE")]
    pub from_date: Option<String>,

    /// Explicit end date (MM/DD/YY)
    #[arg(long, env = "TO_DATE")]
    pub to_date: Option<String>,

    /// Track ticket revisions (msgNo:revNo) instead of only msgNo
    #[arg(long, env = "TRACK_REVISIONS", default_value_t = true)]
    pub track_revisions: bool,

    /// Fetch ticket detail pages (SearchByStateTicketView) for richer Discord embeds & filtering
    #[arg(long, env = "FETCH_DETAILS", default_value_t = true)]
    pub fetch_details: bool,

    /// List all available filter options from the live website and exit
    #[arg(long)]
    pub list_filters: bool,

    /// Run a single scrape pass and exit
    #[arg(long)]
    pub once: bool,

    /// Print matching new tickets to stdout instead of posting to Discord or saving seen state
    #[arg(long)]
    pub dry_run: bool,

    // ---- Website filters (all repeatable / comma-separated for multiple selections) ----
    #[arg(long = "ticket-number", env = "FILTER_TICKET_NUMBERS", value_delimiter = ',')]
    pub ticket_numbers: Vec<String>,

    #[arg(long = "header", env = "FILTER_HEADERS", value_delimiter = ',')]
    pub headers: Vec<String>,

    #[arg(long = "trans-type", env = "FILTER_TRANS_TYPES", value_delimiter = ',')]
    pub trans_types: Vec<String>,

    #[arg(long = "county", env = "FILTER_COUNTIES", value_delimiter = ',')]
    pub counties: Vec<String>,

    #[arg(long = "delivery-method", env = "FILTER_DELIVERY_METHODS", value_delimiter = ',')]
    pub delivery_methods: Vec<String>,

    #[arg(long = "attachment", env = "FILTER_ATTACHMENT", value_delimiter = ',')]
    pub attachments: Vec<String>,

    #[arg(long = "street-number", visible_alias = "dig-address", env = "FILTER_STREET_NUMBERS", value_delimiter = ',')]
    pub street_numbers: Vec<String>,

    #[arg(long = "street-name", visible_alias = "dig-street", env = "FILTER_STREET_NAMES", value_delimiter = ',')]
    pub street_names: Vec<String>,

    #[arg(long = "cross-street", env = "FILTER_CROSS_STREETS", value_delimiter = ',')]
    pub cross_streets: Vec<String>,

    #[arg(long = "city-place", visible_alias = "municipality", alias = "city", env = "FILTER_CITY_PLACES", value_delimiter = ',')]
    pub city_places: Vec<String>,

    #[arg(long = "township", env = "FILTER_TOWNSHIPS", value_delimiter = ',')]
    pub townships: Vec<String>,

    #[arg(long = "range", env = "FILTER_RANGES", value_delimiter = ',')]
    pub ranges: Vec<String>,

    #[arg(long = "sq", visible_alias = "section", env = "FILTER_SQ", value_delimiter = ',')]
    pub sqs: Vec<String>,

    #[arg(long = "quarter", env = "FILTER_QUARTERS", value_delimiter = ',')]
    pub quarter_sections: Vec<String>,

    #[arg(long = "location", env = "FILTER_LOCATIONS", value_delimiter = ',')]
    pub locations: Vec<String>,

    #[arg(long = "remarks", env = "FILTER_REMARKS", value_delimiter = ',')]
    pub remarks: Vec<String>,

    #[arg(long = "contact-name", env = "FILTER_CONTACT_NAMES", value_delimiter = ',')]
    pub contact_names: Vec<String>,

    #[arg(long = "caller-id", env = "FILTER_CALLER_IDS", value_delimiter = ',')]
    pub caller_ids: Vec<String>,

    #[arg(long = "company-name", env = "FILTER_COMPANY_NAMES", value_delimiter = ',')]
    pub company_names: Vec<String>,

    #[arg(long = "caller-phone", env = "FILTER_CALLER_PHONES", value_delimiter = ',')]
    pub caller_phones: Vec<String>,

    #[arg(long = "fax", env = "FILTER_FAXES", value_delimiter = ',')]
    pub faxes: Vec<String>,

    #[arg(long = "email", env = "FILTER_EMAILS", value_delimiter = ',')]
    pub emails: Vec<String>,

    #[arg(long = "alt-name", env = "FILTER_ALT_NAMES", value_delimiter = ',')]
    pub alt_names: Vec<String>,

    #[arg(long = "type-of-work", env = "FILTER_TYPE_OF_WORK", value_delimiter = ',')]
    pub type_of_works: Vec<String>,

    #[arg(long = "work-done-for", visible_alias = "working-for", env = "FILTER_WORK_DONE_FOR", value_delimiter = ',')]
    pub work_done_fors: Vec<String>,

    #[arg(long = "duration", env = "FILTER_DURATION", value_delimiter = ',')]
    pub durations: Vec<String>,

    #[arg(long = "duration-time", env = "FILTER_DURATION_TIME", value_delimiter = ',')]
    pub duration_times: Vec<String>,

    #[arg(long = "depth", env = "FILTER_DEPTHS", value_delimiter = ',')]
    pub depths: Vec<String>,

    #[arg(long = "explosives", env = "FILTER_EXPLOSIVES", value_delimiter = ',')]
    pub explosives: Vec<String>,

    #[arg(long = "right-of-way", env = "FILTER_RIGHT_OF_WAY", value_delimiter = ',')]
    pub right_of_ways: Vec<String>,

    #[arg(long = "tunnel-bore", env = "FILTER_TUNNEL_BORE", value_delimiter = ',')]
    pub tunnel_bores: Vec<String>,

    #[arg(long = "area-marked", env = "FILTER_AREA_MARKED", value_delimiter = ',')]
    pub area_markeds: Vec<String>,

    #[arg(long = "trenchless", env = "FILTER_TRENCHLESS", value_delimiter = ',')]
    pub trenchlesses: Vec<String>,

    #[arg(long = "plowing", env = "FILTER_PLOWING", value_delimiter = ',')]
    pub plowings: Vec<String>,

    #[arg(long = "backhoe", env = "FILTER_BACKHOE", value_delimiter = ',')]
    pub backhoes: Vec<String>,

    #[arg(long = "other", env = "FILTER_OTHER", value_delimiter = ',')]
    pub others: Vec<String>,

    #[arg(long = "job-number", env = "FILTER_JOB_NUMBERS", value_delimiter = ',')]
    pub job_numbers: Vec<String>,

    #[arg(long = "won", visible_alias = "work-order-number", env = "FILTER_WORK_ORDER_NUMBERS", value_delimiter = ',')]
    pub work_order_numbers: Vec<String>,

    #[arg(long = "pn", visible_alias = "project-number", env = "FILTER_PROJECT_NUMBERS", value_delimiter = ',')]
    pub project_numbers: Vec<String>,

    #[arg(long = "edop", visible_alias = "extent", env = "FILTER_EDOP", value_delimiter = ',')]
    pub edops: Vec<String>,

    #[arg(long = "md-subcontractor-company", env = "FILTER_MD_SUB_COMPANIES", value_delimiter = ',')]
    pub md_subcontractor_companies: Vec<String>,

    #[arg(long = "md-subcontractor-name", env = "FILTER_MD_SUB_NAMES", value_delimiter = ',')]
    pub md_subcontractor_names: Vec<String>,

    #[arg(long = "md-subcontractor-email", env = "FILTER_MD_SUB_EMAILS", value_delimiter = ',')]
    pub md_subcontractor_emails: Vec<String>,

    #[arg(long = "meet-project-title", env = "FILTER_MEET_PROJECT_TITLES", value_delimiter = ',')]
    pub meet_project_titles: Vec<String>,

    #[arg(long = "meet-street-number", env = "FILTER_MEET_STREET_NUMBERS", value_delimiter = ',')]
    pub meet_street_numbers: Vec<String>,

    #[arg(long = "meet-street-name", env = "FILTER_MEET_STREET_NAMES", value_delimiter = ',')]
    pub meet_street_names: Vec<String>,

    #[arg(long = "meet-cross-street", env = "FILTER_MEET_CROSS_STREETS", value_delimiter = ',')]
    pub meet_cross_streets: Vec<String>,

    #[arg(long = "meet-city", env = "FILTER_MEET_CITIES", value_delimiter = ',')]
    pub meet_cities: Vec<String>,

    #[arg(long = "meet-county", env = "FILTER_MEET_COUNTIES", value_delimiter = ',')]
    pub meet_counties: Vec<String>,

    #[arg(long = "poly-points", env = "FILTER_POLY_POINTS")]
    pub poly_points: Vec<String>,

    /// Generic query parameter override (key=value, repeatable for multi-select)
    #[arg(long = "param")]
    pub extra_params: Vec<String>,

    /// Local post-filter: field:substr, field:=exact, field:~regex (repeatable; same field OR'd, different fields AND'd)
    #[arg(long = "local-filter", env = "LOCAL_FILTERS", value_delimiter = ';')]
    pub local_filters: Vec<String>,

    /// Regex-to-message rules: REGEX=>MESSAGE (or REGEX=MESSAGE), repeatable or ';'-separated in MENTION_RULES
    #[arg(long = "mention-rule", env = "MENTION_RULES", value_delimiter = ';')]
    pub mention_rules: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MentionRuleConfig {
    pub pattern: String,
    pub content: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct FileConfig {
    pub state: Option<String>,
    pub lookback_days: Option<i64>,
    pub from_date: Option<String>,
    pub to_date: Option<String>,
    pub track_revisions: Option<bool>,
    pub fetch_details: Option<bool>,

    pub ticket_numbers: Vec<String>,
    pub headers: Vec<String>,
    pub trans_types: Vec<String>,
    pub counties: Vec<String>,
    pub delivery_methods: Vec<String>,
    pub attachments: Vec<String>,
    pub street_numbers: Vec<String>,
    pub street_names: Vec<String>,
    pub cross_streets: Vec<String>,
    pub city_places: Vec<String>,
    pub townships: Vec<String>,
    pub ranges: Vec<String>,
    pub sqs: Vec<String>,
    pub quarter_sections: Vec<String>,
    pub locations: Vec<String>,
    pub remarks: Vec<String>,
    pub contact_names: Vec<String>,
    pub caller_ids: Vec<String>,
    pub company_names: Vec<String>,
    pub caller_phones: Vec<String>,
    pub faxes: Vec<String>,
    pub emails: Vec<String>,
    pub alt_names: Vec<String>,
    pub type_of_works: Vec<String>,
    #[serde(alias = "working_fors")]
    pub work_done_fors: Vec<String>,
    pub durations: Vec<String>,
    pub duration_times: Vec<String>,
    pub depths: Vec<String>,
    pub explosives: Vec<String>,
    pub right_of_ways: Vec<String>,
    pub tunnel_bores: Vec<String>,
    pub area_markeds: Vec<String>,
    pub trenchlesses: Vec<String>,
    pub plowings: Vec<String>,
    pub backhoes: Vec<String>,
    pub others: Vec<String>,
    pub job_numbers: Vec<String>,
    pub work_order_numbers: Vec<String>,
    pub project_numbers: Vec<String>,
    pub edops: Vec<String>,
    pub md_subcontractor_companies: Vec<String>,
    pub md_subcontractor_names: Vec<String>,
    pub md_subcontractor_emails: Vec<String>,
    pub meet_project_titles: Vec<String>,
    pub meet_street_numbers: Vec<String>,
    pub meet_street_names: Vec<String>,
    pub meet_cross_streets: Vec<String>,
    pub meet_cities: Vec<String>,
    pub meet_counties: Vec<String>,
    pub poly_points: Vec<String>,
    pub extra_params: BTreeMap<String, Vec<String>>,
    pub local_filters: Vec<String>,
    pub mention_rules: Vec<MentionRuleConfig>,
}

#[derive(Debug, Clone)]
pub enum MatchOp {
    Contains(String),
    Exact(String),
    Regex(Regex),
}

#[derive(Debug, Clone)]
pub struct LocalFilterRule {
    pub field: String,
    pub op: MatchOp,
}

#[derive(Debug, Clone)]
pub struct MentionRule {
    pub regex: Regex,
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct EffectiveFilters {
    pub state: String,
    pub from_date: Option<String>,
    pub to_date: Option<String>,
    pub lookback_days: i64,
    pub counties: Vec<String>,
    pub meet_counties: Vec<String>,
    pub delivery_methods: Vec<String>,
    pub quarter_sections: Vec<String>,
    pub single_value_dims: Vec<(String, Vec<String>)>,
    pub poly_points: Vec<String>,
    pub local_rules_by_field: HashMap<String, Vec<LocalFilterRule>>,
    pub mention_rules: Vec<MentionRule>,
}

fn pick_vec(cli_vals: &[String], file_vals: &[String]) -> Vec<String> {
    if !cli_vals.is_empty() {
        cli_vals.to_vec()
    } else {
        file_vals.to_vec()
    }
}

pub fn load_effective_filters(cli: &Cli) -> Result<EffectiveFilters> {
    let fc = if let Some(path) = &cli.config {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read config file {}", path.display()))?;
        toml::from_str::<FileConfig>(&raw)
            .with_context(|| format!("Failed to parse TOML config {}", path.display()))?
    } else {
        FileConfig::default()
    };

    let state = if cli.state != "nj" {
        cli.state.clone()
    } else {
        fc.state.unwrap_or_else(|| cli.state.clone())
    }
    .to_lowercase();

    let counties = pick_vec(&cli.counties, &fc.counties);
    let meet_counties = pick_vec(&cli.meet_counties, &fc.meet_counties);
    let delivery_methods = pick_vec(&cli.delivery_methods, &fc.delivery_methods);
    let quarter_sections = pick_vec(&cli.quarter_sections, &fc.quarter_sections);
    let poly_points = pick_vec(&cli.poly_points, &fc.poly_points);

    let mut dims: Vec<(String, Vec<String>)> = Vec::new();
    let mut push_dim = |key: &str, cli_v: &[String], file_v: &[String]| {
        let vals = pick_vec(cli_v, file_v);
        if !vals.is_empty() {
            dims.push((key.to_string(), vals));
        }
    };

    push_dim("ti", &cli.ticket_numbers, &fc.ticket_numbers);
    push_dim("h", &cli.headers, &fc.headers);
    push_dim("tt", &cli.trans_types, &fc.trans_types);
    push_dim("a", &cli.attachments, &fc.attachments);
    push_dim("sno", &cli.street_numbers, &fc.street_numbers);
    push_dim("sna", &cli.street_names, &fc.street_names);
    push_dim("cs", &cli.cross_streets, &fc.cross_streets);
    push_dim("cpl", &cli.city_places, &fc.city_places);
    push_dim("to", &cli.townships, &fc.townships);
    push_dim("ra", &cli.ranges, &fc.ranges);
    push_dim("sq", &cli.sqs, &fc.sqs);
    push_dim("l", &cli.locations, &fc.locations);
    push_dim("re", &cli.remarks, &fc.remarks);
    push_dim("cn", &cli.contact_names, &fc.contact_names);
    push_dim("ci", &cli.caller_ids, &fc.caller_ids);
    push_dim("cna", &cli.company_names, &fc.company_names);
    push_dim("cph", &cli.caller_phones, &fc.caller_phones);
    push_dim("f", &cli.faxes, &fc.faxes);
    push_dim("em", &cli.emails, &fc.emails);
    push_dim("alt", &cli.alt_names, &fc.alt_names);
    push_dim("tow", &cli.type_of_works, &fc.type_of_works);
    push_dim("wdf", &cli.work_done_fors, &fc.work_done_fors);
    push_dim("d", &cli.durations, &fc.durations);
    push_dim("dt", &cli.duration_times, &fc.duration_times);
    push_dim("dpt", &cli.depths, &fc.depths);
    push_dim("ex", &cli.explosives, &fc.explosives);
    push_dim("row", &cli.right_of_ways, &fc.right_of_ways);
    push_dim("tb", &cli.tunnel_bores, &fc.tunnel_bores);
    push_dim("am", &cli.area_markeds, &fc.area_markeds);
    push_dim("tr", &cli.trenchlesses, &fc.trenchlesses);
    push_dim("pl", &cli.plowings, &fc.plowings);
    push_dim("bh", &cli.backhoes, &fc.backhoes);
    push_dim("ot", &cli.others, &fc.others);
    push_dim("jn", &cli.job_numbers, &fc.job_numbers);
    push_dim("won", &cli.work_order_numbers, &fc.work_order_numbers);
    push_dim("pn", &cli.project_numbers, &fc.project_numbers);
    push_dim("edop", &cli.edops, &fc.edops);
    push_dim("mdsc", &cli.md_subcontractor_companies, &fc.md_subcontractor_companies);
    push_dim("mdsn", &cli.md_subcontractor_names, &fc.md_subcontractor_names);
    push_dim("mdse", &cli.md_subcontractor_emails, &fc.md_subcontractor_emails);
    push_dim("meetspt", &cli.meet_project_titles, &fc.meet_project_titles);
    push_dim("meetsno", &cli.meet_street_numbers, &fc.meet_street_numbers);
    push_dim("meetsna", &cli.meet_street_names, &fc.meet_street_names);
    push_dim("meetcs", &cli.meet_cross_streets, &fc.meet_cross_streets);
    push_dim("meetcpl", &cli.meet_cities, &fc.meet_cities);

    // Merge extra --param key=val and TOML extra_params
    let mut extra_map: BTreeMap<String, Vec<String>> = fc.extra_params;
    for kv in &cli.extra_params {
        if let Some((k, v)) = kv.split_once('=') {
            extra_map
                .entry(k.trim().to_string())
                .or_default()
                .push(v.to_string());
        }
    }
    for (k, vs) in extra_map {
        if !vs.is_empty() {
            dims.push((k, vs));
        }
    }

    let raw_local = pick_vec(&cli.local_filters, &fc.local_filters);
    let mut local_rules_by_field: HashMap<String, Vec<LocalFilterRule>> = HashMap::new();
    for item in raw_local {
        let rule = parse_local_filter(&item)?;
        local_rules_by_field
            .entry(rule.field.clone())
            .or_default()
            .push(rule);
    }

    let mut mention_rules = Vec::new();
    if !cli.mention_rules.is_empty() {
        for item in &cli.mention_rules {
            if !item.trim().is_empty() {
                mention_rules.push(parse_mention_rule(item)?);
            }
        }
    } else {
        for mr in &fc.mention_rules {
            mention_rules.push(compile_mention_rule(&mr.pattern, &mr.content)?);
        }
    }

    Ok(EffectiveFilters {
        state,
        from_date: cli.from_date.clone().or(fc.from_date),
        to_date: cli.to_date.clone().or(fc.to_date),
        lookback_days: fc.lookback_days.unwrap_or(cli.lookback_days),
        counties,
        meet_counties,
        delivery_methods,
        quarter_sections,
        single_value_dims: dims,
        poly_points,
        local_rules_by_field,
        mention_rules,
    })
}

fn compile_mention_rule(pattern: &str, content: &str) -> Result<MentionRule> {
    let pat = pattern.trim();
    let msg = content.trim();
    if pat.is_empty() || msg.is_empty() {
        anyhow::bail!("Mention rule must have non-empty regex pattern and message content");
    }
    let regex = RegexBuilder::new(pat)
        .case_insensitive(true)
        .build()
        .with_context(|| format!("Invalid regex in mention rule: '{pat}'"))?;
    Ok(MentionRule {
        regex,
        content: msg.to_string(),
    })
}

fn parse_mention_rule(spec: &str) -> Result<MentionRule> {
    if let Some((pat, msg)) = spec.split_once("=>") {
        compile_mention_rule(pat, msg)
    } else if let Some((pat, msg)) = spec.split_once('=') {
        compile_mention_rule(pat, msg)
    } else {
        anyhow::bail!(
            "Malformed mention rule '{spec}' (expected REGEX=>MESSAGE or REGEX=MESSAGE)"
        );
    }
}

fn parse_local_filter(spec: &str) -> Result<LocalFilterRule> {
    if let Some((f, v)) = spec.split_once(":=") {
        Ok(LocalFilterRule {
            field: f.trim().to_lowercase(),
            op: MatchOp::Exact(v.trim().to_string()),
        })
    } else if let Some((f, v)) = spec.split_once(":~") {
        let rx = Regex::new(&format!("(?i){}", v.trim()))
            .with_context(|| format!("Invalid regex in local filter: {spec}"))?;
        Ok(LocalFilterRule {
            field: f.trim().to_lowercase(),
            op: MatchOp::Regex(rx),
        })
    } else if let Some((f, v)) = spec.split_once(':') {
        Ok(LocalFilterRule {
            field: f.trim().to_lowercase(),
            op: MatchOp::Contains(v.trim().to_lowercase()),
        })
    } else {
        anyhow::bail!("Malformed local filter '{spec}' (expected field:substr, field:=exact, or field:~regex)");
    }
}

impl EffectiveFilters {
    /// Resolve `fd` and `td` in `MM/DD/YY` format (America/New_York).
    pub fn resolve_dates(&self) -> (String, String) {
        let now_ny = Utc::now().with_timezone(&New_York).date_naive();
        let td = self
            .to_date
            .clone()
            .unwrap_or_else(|| now_ny.format("%m/%d/%y").to_string());
        let fd = self.from_date.clone().unwrap_or_else(|| {
            let start = now_ny - Duration::days(self.lookback_days.max(0));
            start.format("%m/%d/%y").to_string()
        });
        (fd, td)
    }

    /// Build all `ticketSearchAndStatus2` query parameter maps, expanding multi-select
    /// single-value server parameters via Cartesian product while sending `co` and `meetco`
    /// natively as JSON arrays.
    pub fn build_query_sets(&self) -> Vec<Vec<(String, String)>> {
        let (fd, td) = self.resolve_dates();

        let counties_json = if self.counties.is_empty() {
            serde_json::to_string(&vec!["Any County"]).unwrap_or_else(|_| "[\"Any County\"]".into())
        } else {
            serde_json::to_string(&self.counties).unwrap_or_else(|_| "[\"Any County\"]".into())
        };

        let meet_counties_json = if self.meet_counties.is_empty() {
            "[]".to_string()
        } else {
            serde_json::to_string(&self.meet_counties).unwrap_or_else(|_| "[]".into())
        };

        let poly = self
            .poly_points
            .first()
            .cloned()
            .unwrap_or_else(|| "[]".to_string());

        let (bp, bf, bw, bi, bx, bm) = if self.delivery_methods.is_empty() {
            ("Y", "Y", "Y", "Y", "Y", "Y")
        } else {
            let has = |name: &str| {
                if self
                    .delivery_methods
                    .iter()
                    .any(|m| m.eq_ignore_ascii_case(name))
                {
                    "Y"
                } else {
                    "N"
                }
            };
            (
                has("phone"),
                has("fax"),
                has("web"),
                has("ivr"),
                has("xml"),
                has("mobile"),
            )
        };

        let has_q = |name: &str| {
            if self
                .quarter_sections
                .iter()
                .any(|q| q.eq_ignore_ascii_case(name))
            {
                "Y"
            } else {
                "N"
            }
        };

        let mut base: BTreeMap<String, String> = BTreeMap::new();
        for (k, v) in [
            ("ti", ""),
            ("s", self.state.as_str()),
            ("state", self.state.as_str()),
            ("fd", fd.as_str()),
            ("td", td.as_str()),
            ("h", "ALL"),
            ("tt", "all"),
            ("a", "N"),
            ("bp", bp),
            ("bf", bf),
            ("bw", bw),
            ("bi", bi),
            ("bx", bx),
            ("bm", bm),
            ("sno", ""),
            ("sna", ""),
            ("cs", ""),
            ("cpl", ""),
            ("co", counties_json.as_str()),
            ("to", ""),
            ("ra", ""),
            ("sq", ""),
            ("l", ""),
            ("re", ""),
            ("cn", ""),
            ("ci", ""),
            ("cna", ""),
            ("cph", ""),
            ("f", ""),
            ("em", ""),
            ("alt", ""),
            ("tow", ""),
            ("wdf", ""),
            ("d", ""),
            ("dt", ""),
            ("ex", ""),
            ("row", ""),
            ("tb", ""),
            ("am", ""),
            ("jn", ""),
            ("won", ""),
            ("pn", ""),
            ("edop", ""),
            ("tr", ""),
            ("pl", ""),
            ("bh", ""),
            ("ot", ""),
            ("q1", has_q("ne")),
            ("q2", has_q("nw")),
            ("q3", has_q("se")),
            ("q4", has_q("sw")),
            ("mdsc", ""),
            ("mdsn", ""),
            ("mdse", ""),
            ("meetspt", ""),
            ("meetsno", ""),
            ("meetsna", ""),
            ("meetcs", ""),
            ("meetcpl", ""),
            ("meetco", meet_counties_json.as_str()),
            ("dpt", ""),
            ("polyPoints", poly.as_str()),
        ] {
            base.insert(k.to_string(), v.to_string());
        }

        let mut combos: Vec<BTreeMap<String, String>> = vec![base];
        for (key, values) in &self.single_value_dims {
            let mut next = Vec::with_capacity(combos.len() * values.len());
            for combo in &combos {
                for val in values {
                    let mut c = combo.clone();
                    c.insert(key.clone(), val.clone());
                    next.push(c);
                }
            }
            combos = next;
        }

        combos
            .into_iter()
            .map(|m| m.into_iter().collect::<Vec<_>>())
            .collect()
    }

    pub fn matches_local(&self, ticket: &crate::models::FullTicket) -> bool {
        for (field, rules) in &self.local_rules_by_field {
            let val = ticket.get_field(field).unwrap_or_default();
            // OR within the same field, AND across different fields
            let any_match = rules.iter().any(|r| match &r.op {
                MatchOp::Exact(target) => val == *target,
                MatchOp::Contains(sub) => val.to_lowercase().contains(sub),
                MatchOp::Regex(rx) => rx.is_match(&val),
            });
            if !any_match {
                return false;
            }
        }
        true
    }

    pub fn resolve_mention_content(&self, ticket: &crate::models::FullTicket) -> Option<String> {
        if self.mention_rules.is_empty() {
            return None;
        }
        let haystack = ticket.searchable_text();
        let mut matched: Vec<String> = Vec::new();
        for rule in &self.mention_rules {
            if rule.regex.is_match(&haystack) && !matched.contains(&rule.content) {
                matched.push(rule.content.clone());
            }
        }
        if matched.is_empty() {
            None
        } else {
            Some(matched.join(" "))
        }
    }
}
