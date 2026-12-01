mod config;
mod discord;
mod models;
mod scraper_client;

use anyhow::{Context, Result};
use chrono::Utc;
use clap::Parser;
use config::{load_effective_filters, Cli, EffectiveFilters};
use models::{FullTicket, SeenEntry, SeenStore};
use reqwest::Client;
use scraper_client::IticClient;
use std::path::Path;
use std::time::Duration;
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

fn load_seen(path: &Path) -> SeenStore {
    match std::fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str::<SeenStore>(&raw).unwrap_or_else(|e| {
            warn!("Could not parse seen file {}: {e}", path.display());
            SeenStore::default()
        }),
        Err(_) => SeenStore::default(),
    }
}

fn save_seen(path: &Path, store: &SeenStore) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_string_pretty(store)?;
    std::fs::write(&tmp, data).with_context(|| format!("Failed writing {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("Failed renaming to {}", path.display()))?;
    Ok(())
}

fn prune_seen(store: &mut SeenStore, retention_days: i64, lookback_days: i64) -> usize {
    if retention_days <= 0 {
        return 0;
    }
    let effective_days = retention_days.max(lookback_days.max(0) + 2);
    let cutoff = Utc::now().timestamp() - effective_days * 86_400;
    let before = store.tickets.len();
    store.tickets.retain(|_, entry| entry.forwarded_at >= cutoff);
    let pruned = before.saturating_sub(store.tickets.len());
    if pruned > 0 {
        info!(
            "Pruned {} expired seen ticket(s) older than {} day(s)",
            pruned, effective_days
        );
    }
    pruned
}

async fn run_pass(
    itic: &IticClient,
    discord_client: &Client,
    cli: &Cli,
    filters: &EffectiveFilters,
    seen: &mut SeenStore,
) -> Result<()> {
    let summaries = itic.search_tickets(filters).await?;
    info!("Fetched {} unique ticket(s) from search", summaries.len());

    let unseen: Vec<_> = summaries
        .into_iter()
        .filter(|t| {
            let k = t.dedup_key(cli.track_revisions);
            !seen.tickets.contains_key(&k)
        })
        .collect();

    let mut new_saved = !cli.dry_run
        && prune_seen(seen, cli.seen_retention_days, filters.lookback_days) > 0;

    if unseen.is_empty() {
        info!("No new tickets.");
        if new_saved {
            save_seen(&cli.seen_file, seen)?;
        }
        return Ok(());
    }

    info!("Processing {} unseen ticket(s)", unseen.len());

    let details = if cli.fetch_details {
        itic.fetch_details_concurrent(&unseen).await
    } else {
        vec![None; unseen.len()]
    };

    for (summary, detail) in unseen.into_iter().zip(details.into_iter()) {
        let key = summary.dedup_key(cli.track_revisions);
        let full = FullTicket { summary, detail };

        if !filters.matches_local(&full) {
            continue;
        }

        let mention_content = filters.resolve_mention_content(&full);

        if cli.dry_run {
            let s = &full.summary;
            println!(
                "[DRY-RUN] #{} (rev {}) | {} | {} | {}, {} | {} | ops={}{}",
                s.display_number(),
                s.rev_no,
                s.tkt_type,
                s.company_name,
                s.addr3.trim(),
                s.city,
                s.county,
                full.detail
                    .as_ref()
                    .map_or(0, |d| d.notified_operators.len()),
                mention_content
                    .as_deref()
                    .map(|m| format!(" | content={m:?}"))
                    .unwrap_or_default()
            );
            continue;
        }

        let webhook_url = cli
            .webhook_url
            .as_deref()
            .context("Missing --webhook-url / DISCORD_WEBHOOK_URL")?;

        match discord::post_ticket_to_discord(
            discord_client,
            webhook_url,
            &cli.base_url,
            &full,
            mention_content.as_deref(),
        )
        .await
        {
            Ok(()) => {
                info!("Posted ticket {} to Discord", key);
                seen.tickets.insert(
                    key,
                    SeenEntry {
                        forwarded_at: Utc::now().timestamp(),
                        ticket_number: full.summary.display_number(),
                        county: full.summary.county.clone(),
                        city: full.summary.city.clone(),
                        company: full.summary.company_name.clone(),
                    },
                );
                new_saved = true;
            }
            Err(e) => {
                warn!("Failed to post ticket {}: {e:#}", key);
            }
        }
    }

    if new_saved && !cli.dry_run {
        save_seen(&cli.seen_file, seen)?;
    }

    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    let filters = load_effective_filters(&cli)?;
    let itic = IticClient::new(&cli.base_url, cli.timeout)?;

    if cli.list_filters {
        itic.print_available_filters(&filters.state).await?;
        return Ok(());
    }

    if !cli.dry_run && cli.webhook_url.as_deref().unwrap_or("").is_empty() {
        anyhow::bail!(
            "DISCORD_WEBHOOK_URL / --webhook-url is required unless --list-filters or --dry-run is used"
        );
    }

    let discord_client = Client::builder()
        .timeout(Duration::from_secs(cli.timeout.max(10)))
        .build()?;

    let mut seen = load_seen(&cli.seen_file);
    info!(
        "Loaded {} seen ticket(s) from {}",
        seen.tickets.len(),
        cli.seen_file.display()
    );

    if cli.once || cli.dry_run {
        return run_pass(&itic, &discord_client, &cli, &filters, &mut seen).await;
    }

    let interval_secs = cli.interval.max(10);
    info!("Starting scrape loop (interval={}s)", interval_secs);

    loop {
        if let Err(e) = run_pass(&itic, &discord_client, &cli, &filters, &mut seen).await {
            error!("Scrape pass failed: {e:#}");
        }

        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(interval_secs)) => {}
            _ = shutdown_signal() => {
                info!("Shutdown signal received, exiting cleanly");
                break;
            }
        }
    }

    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}
