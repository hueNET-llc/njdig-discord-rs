# [njdig-discord-rs](https://github.com/hueNET-llc/njdig-discord-rs)
[![GitHub Workflow Status](https://img.shields.io/github/actions/workflow/status/huenet-llc/njdig-discord-rs/master.yml?branch=master)](https://github.com/huenet-llc/njdig-discord-rs/actions/workflows/master.yml)
[![Docker Image Version (latest by date)](https://img.shields.io/docker/v/rafaelwastaken/njdig-discord-rs)](https://hub.docker.com/r/rafaelwastaken/njdig-discord-rs)

Rust service that scrapes [NJ ITIC (`nj.itic.occinc.com`)](https://nj.itic.occinc.com/ticketSearchAndStatus?db=NJ#) for new dig requests, fetches full ticket details (`SearchByStateTicketView`), and posts rich embeds to a Discord webhook.

## Features

- Queries the site's `ticketSearchAndStatus2` JSON API and `SearchByStateTicketView` detail endpoint directly (no browser needed).
- Supports **every filter option** on the search form, with **multiple selections per filter**:
  - `county` (`co`) and `meet-county` (`meetco`) are sent natively as JSON arrays.
  - All other server-side filters (e.g. `header`, `trans-type`, `city-place`, `company-name`, `type-of-work`, `depth`, `explosives`, etc.) expand into deduplicated query combinations.
  - `delivery-method` (`phone`, `fax`, `web`, `ivr`, `xml`, `mobile`) and `quarter` (`ne`, `nw`, `se`, `sw`) checkbox groups accept multiple selections.
  - `--local-filter` supports `field:substr`, `field:=exact`, and `field:~regex` across both list and detail fields (OR within the same field, AND across different fields).
- Persists seen tickets in `seen_tickets.json` (atomic writes) with Discord `429` rate-limit backoff.
- Multi-arch Docker image (`linux/amd64`, `linux/arm64`) with GitHub Actions workflows for `master` (`:latest`) and `dev` (`:dev`) on self-hosted runners.

## Usage

```bash
# Discover all live filter options (headers, counties, depths, transaction types, etc.)
cargo run -- --list-filters

# Dry-run with multi-select filters
cargo run -- --dry-run --county HUDSON --county BERGEN --header 1 --header 0 --lookback-days 2

# Run continuously posting to Discord
DISCORD_WEBHOOK_URL="https://discord.com/api/webhooks/..." \
  cargo run -- --county MIDDLESEX --county MONMOUTH
```

## Docker

```bash
docker run -d \
  --name njdig-discord-rs \
  --restart unless-stopped \
  -e DISCORD_WEBHOOK_URL="https://discord.com/api/webhooks/..." \
  -e FILTER_COUNTIES="HUDSON,BERGEN" \
  -e FILTER_HEADERS="1,0" \
  -e LOOKBACK_DAYS=1 \
  -v /path/to/data:/data \
  rafaelwastaken/njdig-discord-rs:latest
```

You can also mount `config.toml` (see `config.example.toml`) and pass `-e CONFIG_FILE=/data/config.toml`.

## Environment Variables

| Name | Type | Required | Default | Description |
| ---- | ---- | -------- | ------- | ----------- |
| `DISCORD_WEBHOOK_URL` | `str` | **Yes** | — | Discord webhook URL (not required for `--list-filters` or `--dry-run`) |
| `CONFIG_FILE` | `str` | No | — | Optional path to a TOML configuration file |
| `STATE` | `str` | No | `nj` | State / database code (e.g. `nj`, `ny`, `dc`, `de`, `pa`, `emd`, `wmd`) |
| `ITIC_BASE_URL` | `str` | No | `https://nj.itic.occinc.com` | Base URL of the ITIC ticket search application |
| `SCRAPE_INTERVAL` | `int` | No | `300` | Poll interval in seconds (minimum `10` in loop mode) |
| `REQUEST_TIMEOUT` | `int` | No | `30` | HTTP request timeout in seconds |
| `SEEN_FILE` | `str` | No | `seen_tickets.json` | Path to JSON file persisting seen ticket IDs (`/data/seen_tickets.json` in Docker) |
| `SEEN_RETENTION_DAYS` | `int` | No | `30` | Days to retain seen ticket IDs before pruning (`0` = keep forever) |
| `LOOKBACK_DAYS` | `int` | No | `1` | Rolling lookback days when `FROM_DATE`/`TO_DATE` are unset (`0` = today only) |
| `FROM_DATE` | `str` | No | — | Explicit search start date (`MM/DD/YY`) |
| `TO_DATE` | `str` | No | — | Explicit search end date (`MM/DD/YY`) |
| `TRACK_REVISIONS` | `bool` | No | `true` | Track ticket revisions (`msgNo:revNo`) instead of only `msgNo` |
| `FETCH_DETAILS` | `bool` | No | `true` | Fetch `SearchByStateTicketView` detail pages for richer embeds and filtering |
| `LOCAL_FILTERS` | `str` | No | — | `;`-separated local post-filters (`field:substr`, `field:=exact`, `field:~regex`) |
| `MENTION_RULES` | `str` | No | — | `;`-separated regex-to-message rules (`REGEX=>MESSAGE` or `REGEX=MESSAGE`) |
| `RUST_LOG` | `str` | No | `info` | Logging filter level (`error`, `warn`, `info`, `debug`, `trace`) |

For all search-form `FILTER_*` environment variables (comma-separated for multi-select), run `njdig-discord-rs --list-filters`.

## Mention / Message Content Rules

You can set Discord message `content` (for example, pinging a user `<@USER_ID>` or role `<@&ROLE_ID>`) whenever **any field** in a ticket (street, cross street, municipality, company, working-for, remarks, notified operators, etc.) matches a regex.

- Regexes are **case-insensitive** by default (use `(?-i)` inside a pattern if you need case-sensitive matching).
- Multiple rules are supported. If more than one rule matches the same ticket, their message contents are joined with spaces (deduplicated).
- Format: `REGEX=>MESSAGE` (or `REGEX=MESSAGE`; `=>` is recommended if your regex contains `=`).

### Docker / Environment Variable (`MENTION_RULES`)
Separate multiple rules with `;`:

```bash
docker run -d \
  --name njdig-discord-rs \
  --restart unless-stopped \
  -e DISCORD_WEBHOOK_URL="https://discord.com/api/webhooks/..." \
  -e FILTER_COUNTIES="MORRIS,SUSSEX" \
  -e MENTION_RULES="Waterloo Rd=><@123456789012345678>;Gold Mine Rd=><@&123456789012345678> Emergency check" \
  -v /path/to/data:/data \
  rafaelwastaken/njdig-discord-rs:latest
```

### CLI (`--mention-rule`)
Repeat `--mention-rule` for each rule:

```bash
njdig-discord-rs \
  --mention-rule "Waterloo Rd=><@123456789012345678>" \
  --mention-rule "EMERGENCY=><@&123456789012345678>"
```

### TOML Config (`config.toml`)
```toml
[[mention_rules]]
pattern = "Waterloo Rd"
content = "<@123456789012345678>"

[[mention_rules]]
pattern = "EMERGENCY"
content = "<@&123456789012345678>"
```
