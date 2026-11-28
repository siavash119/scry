use serde::{Deserialize, Serialize};

/// Protocol family supported by an [`ExternalArchiveProvider`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalArchiveKind {
    #[default]
    FoolFuuka,
}

/// User-configurable third-party online imageboard archive (`ExternalArchive`) entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalArchiveProvider {
    pub id: String,
    pub name: String,
    pub domain: String,
    pub base_url: String,
    #[serde(default)]
    pub kind: ExternalArchiveKind,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub boards: Vec<String>,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_interval_ms_override: Option<u64>,
}

fn default_true() -> bool {
    true
}

/// Extracts the normalized lowercase host[:port] from a URL or bare domain string.
pub fn extract_domain_from_url(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

/// Parses a comma- or whitespace-separated board list into normalized lowercase board codes,
/// preserving first-seen order without duplicates.
pub fn parse_board_csv(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for token in raw.split([',', ' ', '\t', '\n', '\r']) {
        let clean = token.trim().trim_matches('/').to_ascii_lowercase();
        if !clean.is_empty()
            && clean.len() <= 16
            && clean
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            && !out.contains(&clean)
        {
            out.push(clean);
        }
    }
    out
}

/// Formats a slice of board codes into a comma-separated string (`"g, v, tv"`).
pub fn format_board_csv(boards: &[String]) -> String {
    boards.join(", ")
}

fn normalize_board_vec(boards: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(boards.len());
    for b in boards {
        let clean = b.trim().trim_matches('/').to_ascii_lowercase();
        if !clean.is_empty() && !out.contains(&clean) {
            out.push(clean);
        }
    }
    out
}

fn slugify_provider_id(raw: &str) -> String {
    let mut s = String::with_capacity(raw.len());
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            s.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !s.is_empty() {
            s.push('-');
            prev_dash = true;
        }
    }
    while s.ends_with('-') {
        s.pop();
    }
    if s.is_empty() {
        "custom-archive".to_string()
    } else {
        s
    }
}

impl ExternalArchiveProvider {
    /// Returns `true` when `self.base_url` targets a local loopback HTTP endpoint (`127.*`, `[::1]`, or `localhost`).
    pub fn is_loopback(&self) -> bool {
        let lower = self.base_url.trim().to_ascii_lowercase();
        lower.starts_with("http://127.")
            || lower.starts_with("http://[::1]:")
            || lower == "http://[::1]"
            || lower.starts_with("http://localhost:")
            || lower == "http://localhost"
    }

    /// Returns the isolated [`bough_core::CookieDomainSpec`] for this `ExternalArchive` provider
    /// (with zero cross-domain aliases so third-party archives never share cookies).
    pub fn cookie_domain_spec(&self) -> Option<bough_core::CookieDomainSpec> {
        let dom = bough_core::normalize_cookie_domain(if !self.domain.trim().is_empty() {
            &self.domain
        } else {
            &self.base_url
        });
        if dom.is_empty() {
            return None;
        }
        let base_host = bough_core::normalize_cookie_domain(&self.base_url);
        let mut spec = bough_core::CookieDomainSpec::new(dom.clone());
        if !base_host.is_empty() && base_host != dom && bough_core::host_matches_domain(&base_host, &dom) {
            // Subdomains like `archive.palanq.win` already match `palanq.win`; no extra alias needed.
        } else if !base_host.is_empty() && base_host != dom {
            spec = spec.with_aliases([base_host]);
        }
        Some(spec)
    }

    /// Returns `true` when this provider is enabled and archives post/thread JSON (`boards`) for `board`.
    pub fn covers_board(&self, board: &str) -> bool {
        if !self.enabled {
            return false;
        }
        let clean = board.trim().trim_matches('/');
        !clean.is_empty() && self.boards.iter().any(|b| b.eq_ignore_ascii_case(clean))
    }

    /// Returns `true` when this provider is enabled and hosts full media (`files`) for `board`.
    pub fn covers_files(&self, board: &str) -> bool {
        if !self.enabled {
            return false;
        }
        let clean = board.trim().trim_matches('/');
        !clean.is_empty() && self.files.iter().any(|b| b.eq_ignore_ascii_case(clean))
    }

    /// Constructs the FoolFuuka thread JSON endpoint URL (`/_/api/chan/thread/?board=<b>&num=<n>`).
    pub fn foolfuuka_thread_url(&self, board: &str, thread_no: u64) -> String {
        let base = self.base_url.trim().trim_end_matches('/');
        let b = board.trim().trim_matches('/');
        format!("{base}/_/api/chan/thread/?board={b}&num={thread_no}")
    }

    /// Constructs the FoolFuuka single-post lookup endpoint URL (`/_/api/chan/post/?board=<b>&num=<n>`).
    pub fn foolfuuka_post_url(&self, board: &str, post_no: u64) -> String {
        let base = self.base_url.trim().trim_end_matches('/');
        let b = board.trim().trim_matches('/');
        format!("{base}/_/api/chan/post/?board={b}&num={post_no}")
    }

    /// Normalizes URLs, domain, IDs, board lists, and optional interval overrides in place.
    pub fn normalize(&mut self, min_ms: u64, max_ms: u64) {
        let trimmed_base = self.base_url.trim().trim_end_matches('/').to_string();
        let mut derived_domain = extract_domain_from_url(&self.domain);
        if derived_domain.is_empty() {
            derived_domain = extract_domain_from_url(&trimmed_base);
        }
        self.domain = derived_domain;
        if trimmed_base.is_empty() && !self.domain.is_empty() {
            self.base_url = format!("https://{}", self.domain);
        } else if !trimmed_base.starts_with("http://") && !trimmed_base.starts_with("https://") {
            self.base_url = format!("https://{trimmed_base}");
        } else {
            self.base_url = trimmed_base;
        }
        if self.domain.is_empty() {
            self.domain = extract_domain_from_url(&self.base_url);
        }
        let trimmed_name = self.name.trim().to_string();
        self.name = if trimmed_name.is_empty() {
            self.domain.clone()
        } else {
            trimmed_name
        };
        if self.id.trim().is_empty() {
            self.id = slugify_provider_id(&self.domain);
        } else {
            self.id = self.id.trim().to_string();
        }
        self.boards = normalize_board_vec(&self.boards);
        self.files = normalize_board_vec(&self.files);
        self.min_interval_ms_override = self
            .min_interval_ms_override
            .map(|ms| ms.clamp(min_ms, max_ms));
    }
}

/// Built-in default prioritized `ExternalArchive` providers (`FoolFuuka`).
pub fn default_external_archive_providers() -> Vec<ExternalArchiveProvider> {
    let desu_boards: Vec<String> = [
        "a", "aco", "an", "c", "co", "d", "fit", "g", "his", "int", "k", "m", "mlp", "mu", "q",
        "qa", "r9k", "tg", "trash", "vr", "wsg",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();

    let fourplebs_boards: Vec<String> = [
        "adv", "f", "hr", "mlpol", "mo", "o", "pol", "s4s", "sp", "tg", "trv", "tv", "x",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();

    let b4k_boards: Vec<String> = ["g", "mlp", "v", "vg", "vm", "vmg", "vp", "vrpg", "vst"]
        .into_iter()
        .map(str::to_string)
        .collect();

    let thebarchive_boards: Vec<String> = ["b", "bant"].into_iter().map(str::to_string).collect();

    let palanq_boards: Vec<String> = [
        "c", "e", "f", "gif", "h", "hc", "hm", "hr", "ic", "n", "news", "out", "po", "pol", "r",
        "s", "soc", "t", "toy", "u", "vt", "w", "wg", "wsr", "y",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();

    vec![
        ExternalArchiveProvider {
            id: "desuarchive".to_string(),
            name: "Desuarchive".to_string(),
            domain: "desuarchive.org".to_string(),
            base_url: "https://desuarchive.org".to_string(),
            kind: ExternalArchiveKind::FoolFuuka,
            enabled: true,
            boards: desu_boards.clone(),
            files: desu_boards,
            min_interval_ms_override: None,
        },
        ExternalArchiveProvider {
            id: "4plebs".to_string(),
            name: "4plebs".to_string(),
            domain: "archive.4plebs.org".to_string(),
            base_url: "https://archive.4plebs.org".to_string(),
            kind: ExternalArchiveKind::FoolFuuka,
            enabled: true,
            boards: fourplebs_boards.clone(),
            files: fourplebs_boards,
            min_interval_ms_override: None,
        },
        ExternalArchiveProvider {
            id: "b4k".to_string(),
            name: "arch.b4k.dev".to_string(),
            domain: "arch.b4k.dev".to_string(),
            base_url: "https://arch.b4k.dev".to_string(),
            kind: ExternalArchiveKind::FoolFuuka,
            enabled: true,
            boards: b4k_boards,
            files: Vec::new(),
            min_interval_ms_override: None,
        },
        ExternalArchiveProvider {
            id: "thebarchive".to_string(),
            name: "The /b/ Archive".to_string(),
            domain: "thebarchive.com".to_string(),
            base_url: "https://thebarchive.com".to_string(),
            kind: ExternalArchiveKind::FoolFuuka,
            enabled: true,
            boards: thebarchive_boards.clone(),
            files: thebarchive_boards,
            min_interval_ms_override: None,
        },
        ExternalArchiveProvider {
            id: "palanq".to_string(),
            name: "palanq".to_string(),
            domain: "palanq.win".to_string(),
            base_url: "https://archive.palanq.win".to_string(),
            kind: ExternalArchiveKind::FoolFuuka,
            enabled: true,
            boards: palanq_boards.clone(),
            files: palanq_boards,
            min_interval_ms_override: None,
        },
    ]
}

/// Summary of a manual `4chan X` `archives.json` import operation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ArchivesImportReport {
    pub added: usize,
    pub updated: usize,
    pub skipped_fuuka: usize,
    pub skipped_other: usize,
}

impl ArchivesImportReport {
    pub fn total_imported(&self) -> usize {
        self.added + self.updated
    }

    pub fn summary_message(&self) -> String {
        let total = self.total_imported();
        let mut msg = format!(
            "Imported {total} FoolFuuka archive(s) ({} added, {} updated)",
            self.added, self.updated
        );
        if self.skipped_fuuka > 0 {
            msg.push_str(&format!(
                "; skipped {} legacy Fuuka HTML archive(s)",
                self.skipped_fuuka
            ));
        }
        if self.skipped_other > 0 {
            msg.push_str(&format!("; skipped {} unsupported entry(s)", self.skipped_other));
        }
        msg.push('.');
        msg
    }
}

#[derive(Debug, Deserialize)]
struct FourChanXArchiveEntry {
    #[serde(default)]
    uid: Option<serde_json::Value>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    domain: String,
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    https: Option<bool>,
    #[serde(default)]
    http: Option<bool>,
    #[serde(default)]
    software: String,
    #[serde(default)]
    boards: Vec<String>,
    #[serde(default)]
    files: Vec<String>,
}

/// Parses a `4chan X`-compatible `archives.json` payload (either `[...]` or `{"archives": [...]}`),
/// importing `"software": "foolfuuka"` entries into `providers` (updating matching domains in place
/// and appending new entries) while cleanly skipping legacy `"fuuka"` entries.
pub fn import_4chan_x_archives_json(
    providers: &mut Vec<ExternalArchiveProvider>,
    raw_json: &str,
    min_ms: u64,
    max_ms: u64,
) -> Result<ArchivesImportReport, String> {
    let trimmed = raw_json.trim();
    if trimmed.is_empty() {
        return Err("No archives.json content provided.".to_string());
    }
    let root: serde_json::Value = serde_json::from_str(trimmed)
        .map_err(|e| format!("Invalid archives.json format: {e}"))?;

    let arr = match root {
        serde_json::Value::Array(items) => items,
        serde_json::Value::Object(mut map) => match map.remove("archives") {
            Some(serde_json::Value::Array(items)) => items,
            _ => {
                return Err(
                    "Expected a JSON array of archive definitions in archives.json.".to_string(),
                );
            }
        },
        _ => {
            return Err(
                "Expected a JSON array of archive definitions in archives.json.".to_string(),
            );
        }
    };

    let mut report = ArchivesImportReport::default();

    for item in arr {
        let Ok(entry) = serde_json::from_value::<FourChanXArchiveEntry>(item) else {
            report.skipped_other += 1;
            continue;
        };
        let sw = entry.software.trim().to_ascii_lowercase();
        if sw == "fuuka" {
            report.skipped_fuuka += 1;
            continue;
        }
        if sw != "foolfuuka" {
            report.skipped_other += 1;
            continue;
        }

        let domain = extract_domain_from_url(
            entry
                .base_url
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&entry.domain),
        );
        if domain.is_empty() {
            report.skipped_other += 1;
            continue;
        }

        let scheme = if entry.https.unwrap_or(true) || !entry.http.unwrap_or(false) {
            "https"
        } else {
            "http"
        };
        let base_url = entry
            .base_url
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .unwrap_or_else(|| format!("{scheme}://{domain}"));

        let boards = normalize_board_vec(&entry.boards);
        let files = normalize_board_vec(&entry.files);
        let name = if entry.name.trim().is_empty() {
            domain.clone()
        } else {
            entry.name.trim().to_string()
        };

        if let Some(existing) = providers
            .iter_mut()
            .find(|p| p.domain.eq_ignore_ascii_case(&domain))
        {
            existing.name = name;
            existing.base_url = base_url;
            existing.boards = boards;
            existing.files = files;
            existing.normalize(min_ms, max_ms);
            report.updated += 1;
        } else {
            let base_id = entry
                .id
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    entry.uid.and_then(|v| match v {
                        serde_json::Value::Number(n) => Some(format!("4chanx-{n}")),
                        serde_json::Value::String(s) if !s.trim().is_empty() => {
                            Some(slugify_provider_id(&s))
                        }
                        _ => None,
                    })
                })
                .unwrap_or_else(|| slugify_provider_id(&domain));

            let mut candidate_id = base_id.clone();
            let mut suffix = 2usize;
            while providers.iter().any(|p| p.id == candidate_id) {
                candidate_id = format!("{base_id}-{suffix}");
                suffix += 1;
            }

            let mut created = ExternalArchiveProvider {
                id: candidate_id,
                name,
                domain,
                base_url,
                kind: ExternalArchiveKind::FoolFuuka,
                enabled: true,
                boards,
                files,
                min_interval_ms_override: None,
            };
            created.normalize(min_ms, max_ms);
            providers.push(created);
            report.added += 1;
        }
    }

    if report.total_imported() == 0 && report.skipped_fuuka == 0 {
        return Err("No compatible FoolFuuka archive entries found in JSON.".to_string());
    }

    Ok(report)
}

/// Ensures `base_id` is unique within `providers`, appending `-2`, `-3`, ... if needed.
pub fn unique_provider_id(providers: &[ExternalArchiveProvider], preferred: &str) -> String {
    let base = slugify_provider_id(preferred);
    let mut candidate = base.clone();
    let mut suffix = 2usize;
    while providers.iter().any(|p| p.id == candidate) {
        candidate = format!("{base}-{suffix}");
        suffix += 1;
    }
    candidate
}

// ============================================================================
// FoolFuuka REST JSON Protocol Normalization (`/_/api/chan/thread/` & `/post/`)
// ============================================================================

fn json_u64(v: Option<&serde_json::Value>) -> Option<u64> {
    match v? {
        serde_json::Value::Number(n) => n
            .as_u64()
            .or_else(|| n.as_i64().filter(|&i| i >= 0).map(|i| i as u64)),
        serde_json::Value::String(s) => s.trim().parse::<u64>().ok(),
        serde_json::Value::Bool(b) => Some(u64::from(*b)),
        _ => None,
    }
}

fn json_u32(v: Option<&serde_json::Value>) -> Option<u32> {
    json_u64(v).and_then(|n| u32::try_from(n).ok())
}

fn json_flag_u8(v: Option<&serde_json::Value>) -> Option<u8> {
    match v? {
        serde_json::Value::Bool(b) => Some(u8::from(*b)),
        _ => json_u64(v).map(|n| u8::from(n != 0)),
    }
}

fn json_nonempty_str(v: Option<&serde_json::Value>) -> Option<String> {
    match v? {
        serde_json::Value::String(s) => {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_string())
        }
        _ => None,
    }
}

fn normalize_foolfuuka_capcode(raw: Option<&str>) -> Option<String> {
    match raw?.trim() {
        "" | "N" | "n" | "none" => None,
        "M" | "mod" => Some("mod".to_string()),
        "A" | "admin" => Some("admin".to_string()),
        "D" | "developer" => Some("developer".to_string()),
        "G" | "manager" => Some("manager".to_string()),
        "V" | "verified" => Some("verified".to_string()),
        "F" | "founder" => Some("founder".to_string()),
        other => Some(other.to_ascii_lowercase()),
    }
}

fn escape_html_basic(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Parses an archive quote href or token such as:
/// - `https://desuarchive.org/g/thread/77700/#77702`
/// - `/g/thread/77700/#q77702`
/// - `/g/thread/77700/#77702_1` or `#77702,1`
/// - `https://desuarchive.org/v/post/88801/`
/// - `#q77700` or `#p77700` or `#77700`
fn parse_archive_quote_ref(
    raw: &str,
    current_board: &str,
    current_thread_no: u64,
) -> Option<String> {
    let trimmed = raw.trim().trim_matches(['"', '\'']);
    if trimmed.is_empty() {
        return None;
    }

    let parse_frag_post = |frag: &str| -> Option<(u64, Option<u64>)> {
        let f = frag
            .trim()
            .trim_start_matches('#')
            .trim_start_matches(['q', 'Q', 'p', 'P']);
        if let Some((n_str, sub_str)) = f.split_once(['_', ',']) {
            let no = n_str.parse::<u64>().ok()?;
            let sub = sub_str.parse::<u64>().ok().filter(|&s| s > 0);
            Some((no, sub))
        } else {
            let no = f.parse::<u64>().ok()?;
            Some((no, None))
        }
    };

    // Bare fragment `#q12345` / `#p12345` / `#12345`
    if let Some(frag) = trimmed.strip_prefix('#') {
        let (p_no, sub_opt) = parse_frag_post(frag)?;
        return Some(match sub_opt {
            Some(sub) => format!("&gt;&gt;{p_no},{sub}"),
            None => format!("&gt;&gt;{p_no}"),
        });
    }

    let path_and_frag = if let Some(rest) = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
    {
        let slash_pos = rest.find('/')?;
        &rest[slash_pos..]
    } else if trimmed.starts_with('/') {
        trimmed
    } else {
        return None;
    };

    let (path_part, frag_opt) = match path_and_frag.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (path_and_frag, None),
    };
    let path_clean = path_part.split('?').next().unwrap_or(path_part);
    let segs: Vec<&str> = path_clean
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    match segs.as_slice() {
        [b, "thread", t_str, ..] => {
            let t_no = t_str.parse::<u64>().ok()?;
            let (p_no, sub_opt) = match frag_opt.and_then(parse_frag_post) {
                Some(pair) => pair,
                None => (t_no, None),
            };
            if b.eq_ignore_ascii_case(current_board) && t_no == current_thread_no {
                Some(match sub_opt {
                    Some(sub) => format!("&gt;&gt;{p_no},{sub}"),
                    None => format!("&gt;&gt;{p_no}"),
                })
            } else if b.eq_ignore_ascii_case(current_board) {
                Some(format!(
                    r#"<a href="/{b}/thread/{t_no}#p{p_no}">&gt;&gt;{p_no}</a>"#
                ))
            } else {
                Some(format!(
                    r#"<a href="/{b}/thread/{t_no}#p{p_no}">&gt;&gt;&gt;/{b}/{p_no}</a>"#
                ))
            }
        }
        [b, "post", p_str, ..] => {
            let (p_no, sub_opt) = parse_frag_post(p_str)?;
            if b.eq_ignore_ascii_case(current_board) {
                Some(match sub_opt {
                    Some(sub) => format!("&gt;&gt;{p_no},{sub}"),
                    None => format!("&gt;&gt;{p_no}"),
                })
            } else {
                Some(format!("&gt;&gt;&gt;/{b}/{p_no}"))
            }
        }
        _ => None,
    }
}

/// Normalizes FoolFuuka `comment_processed` (or raw `comment`) HTML so rewritten archive anchors
/// (`/<board>/thread/<t>/#<p>`, `/<board>/post/<p>`, `#q<p>`) become canonical `>>p` / `>>>/board/p`.
pub fn normalize_foolfuuka_comment_html(
    comment_processed: Option<&str>,
    raw_comment: Option<&str>,
    board: &str,
    thread_no: u64,
) -> Option<String> {
    let base_html = if let Some(proc_html) = comment_processed.filter(|s| !s.trim().is_empty()) {
        proc_html.to_string()
    } else {
        let raw = raw_comment.filter(|s| !s.is_empty())?;
        escape_html_basic(&raw.replace("\r\n", "\n")).replace('\n', "<br>")
    };

    // Pass 1: Normalize `<a ... href="...">inner</a>` quote anchors
    let mut pass1 = String::with_capacity(base_html.len());
    let mut cursor = 0usize;
    while let Some(step) = super::post::next_html_anchor(&base_html, cursor) {
        match step {
            super::post::HtmlAnchorStep::Complete {
                a_start,
                after_anchor,
                open_tag,
                href,
                inner_html,
            } => {
                if let Some(prefix) = base_html.get(cursor..a_start) {
                    pass1.push_str(prefix);
                }
                let inner_trimmed = inner_html.trim();
                let is_quote_like_inner = inner_trimmed.starts_with("&gt;&gt;")
                    || inner_trimmed.starts_with(">>")
                    || inner_trimmed.starts_with("#q")
                    || inner_trimmed.starts_with("http://")
                    || inner_trimmed.starts_with("https://")
                    || inner_trimmed.starts_with('/')
                    || open_tag.contains("backlink");

                if is_quote_like_inner
                    && let Some(href) = href
                    && let Some(normalized) = parse_archive_quote_ref(href, board, thread_no)
                {
                    // Preserve explicit `,subnum` from inner text if href dropped it
                    if (inner_trimmed.starts_with("&gt;&gt;") || inner_trimmed.starts_with(">>"))
                        && inner_trimmed.contains(',')
                        && !normalized.contains(',')
                        && !normalized.contains("<a ")
                    {
                        pass1.push_str(inner_trimmed);
                    } else {
                        pass1.push_str(&normalized);
                    }
                } else if let Some(orig) = base_html.get(a_start..after_anchor) {
                    pass1.push_str(orig);
                }
                cursor = after_anchor;
            }
            super::post::HtmlAnchorStep::UnclosedOpenTag {
                a_start,
                body_start,
                open_tag,
            } => {
                if let Some(prefix) = base_html.get(cursor..a_start) {
                    pass1.push_str(prefix);
                }
                pass1.push_str(open_tag);
                cursor = body_start;
            }
        }
    }
    if let Some(tail) = base_html.get(cursor..) {
        pass1.push_str(tail);
    }

    // Pass 2: Normalize standalone `#q<digits>` tokens outside HTML tags
    let mut out = String::with_capacity(pass1.len());
    let mut in_tag = false;
    let mut idx = 0usize;
    let bytes = pass1.as_bytes();
    while idx < pass1.len() {
        let ch_b = bytes[idx];
        if ch_b == b'<' {
            in_tag = true;
            out.push('<');
            idx += 1;
            continue;
        }
        if ch_b == b'>' && in_tag {
            in_tag = false;
            out.push('>');
            idx += 1;
            continue;
        }
        if !in_tag
            && pass1.is_char_boundary(idx)
            && (pass1[idx..].starts_with("#q") || pass1[idx..].starts_with("#Q"))
            && (idx == 0
                || pass1[..idx]
                    .chars()
                    .next_back()
                    .is_some_and(|p| p.is_whitespace() || p == '>' || p == '('))
        {
            let after_q = &pass1[idx + 2..];
            let digit_len: usize = after_q
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .map(char::len_utf8)
                .sum();
            if digit_len > 0 {
                out.push_str("&gt;&gt;");
                out.push_str(&after_q[..digit_len]);
                idx += 2 + digit_len;
                continue;
            }
        }
        if let Some(ch) = pass1[idx..].chars().next() {
            out.push(ch);
            idx += ch.len_utf8();
        } else {
            break;
        }
    }

    Some(out)
}

fn parse_foolfuuka_post_object(
    obj: &serde_json::Map<String, serde_json::Value>,
    board: &str,
    fallback_thread_no: u64,
    any_files_archive_for_board: bool,
) -> Option<(super::post::Post, u64)> {
    let no = json_u64(obj.get("num"))?;
    let subnum = json_u64(obj.get("subnum")).unwrap_or(0);
    let is_op = json_flag_u8(obj.get("op")).unwrap_or(0) == 1;
    let thread_num = json_u64(obj.get("thread_num"))
        .filter(|&t| t > 0)
        .unwrap_or(if is_op { no } else { fallback_thread_no });
    let resto = if is_op && subnum == 0 { 0 } else { thread_num };
    let time = json_u64(obj.get("timestamp")).unwrap_or(0);
    let name = json_nonempty_str(obj.get("name")).unwrap_or_else(|| "Anonymous".to_string());
    let trip = json_nonempty_str(obj.get("trip"));
    let id = json_nonempty_str(obj.get("poster_hash"));
    let capcode = normalize_foolfuuka_capcode(
        obj.get("capcode").and_then(|v| v.as_str()),
    );
    let country = json_nonempty_str(obj.get("poster_country")).filter(|c| c != "XX");
    let country_name = json_nonempty_str(obj.get("poster_country_name"));
    let sub = json_nonempty_str(obj.get("title"));
    let now = json_nonempty_str(obj.get("fourchan_date"));
    let sticky = json_flag_u8(obj.get("sticky")).filter(|&v| v != 0);
    let closed = json_flag_u8(obj.get("locked")).filter(|&v| v != 0);
    let deleted = if subnum > 0 {
        None
    } else {
        json_flag_u8(obj.get("deleted")).filter(|&v| v != 0)
    };

    let com = normalize_foolfuuka_comment_html(
        obj.get("comment_processed").and_then(|v| v.as_str()),
        obj.get("comment").and_then(|v| v.as_str()),
        board,
        thread_num,
    );

    let mut tim = None;
    let mut filename = None;
    let mut ext = None;
    let mut fsize = None;
    let mut md5 = None;
    let mut w = None;
    let mut h = None;
    let mut tn_w = None;
    let mut tn_h = None;
    let mut spoiler = None;
    let mut archive_thumb_url = None;
    let mut archive_media_url = None;
    let mut archive_media_unavailable = false;

    if let Some(serde_json::Value::Object(m)) = obj.get("media") {
        let media_orig = json_nonempty_str(m.get("media_orig"))
            .or_else(|| json_nonempty_str(m.get("media")));
        if let Some(ref orig_name) = media_orig
            && let Some((stem, extension)) = orig_name.rsplit_once('.')
        {
            let parsed_ext = format!(".{}", extension.to_ascii_lowercase());
            let parsed_tim = stem
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse::<u64>()
                .ok()
                .unwrap_or_else(|| time.saturating_mul(1000).saturating_add(no % 1000));
            tim = Some(parsed_tim);
            ext = Some(parsed_ext);
        }
        if let Some(raw_fname) = json_nonempty_str(m.get("media_filename")) {
            let stripped = match ext.as_deref() {
                Some(e)
                    if raw_fname.len() > e.len()
                        && raw_fname.is_char_boundary(raw_fname.len() - e.len())
                        && raw_fname[raw_fname.len() - e.len()..].eq_ignore_ascii_case(e) =>
                {
                    raw_fname[..raw_fname.len() - e.len()].to_string()
                }
                _ => raw_fname,
            };
            filename = Some(stripped);
            if tim.is_none() {
                tim = Some(time.saturating_mul(1000).saturating_add(no % 1000));
                ext = Some(".jpg".to_string());
            }
        }
        fsize = json_u64(m.get("media_size"));
        md5 = json_nonempty_str(m.get("media_hash"));
        w = json_u32(m.get("media_w"));
        h = json_u32(m.get("media_h"));
        tn_w = json_u32(m.get("preview_w"));
        tn_h = json_u32(m.get("preview_h"));
        spoiler = json_flag_u8(m.get("spoiler")).filter(|&v| v != 0);
        archive_thumb_url = json_nonempty_str(m.get("thumb_link"))
            .filter(|u| u.starts_with("http://") || u.starts_with("https://"));
        archive_media_url = json_nonempty_str(m.get("media_link"))
            .filter(|u| u.starts_with("http://") || u.starts_with("https://"));
        let banned = json_flag_u8(m.get("banned")).unwrap_or(0) != 0;
        if tim.is_some()
            && archive_media_url.is_none()
            && (banned || !any_files_archive_for_board)
        {
            archive_media_unavailable = true;
        }
    }

    let quote_targets = com
        .as_deref()
        .map(super::post::extract_html_quote_targets)
        .unwrap_or_default();

    let mut post = super::post::Post {
        no,
        subnum,
        resto,
        sticky,
        closed,
        now,
        time,
        name,
        trip,
        id,
        capcode,
        country,
        country_name,
        sub,
        com,
        tim,
        filename,
        ext,
        fsize,
        md5,
        w,
        h,
        tn_w,
        tn_h,
        filedeleted: None,
        deleted,
        spoiler,
        custom_spoiler: None,
        omitted_posts: None,
        omitted_images: None,
        replies: None,
        images: None,
        bumplimit: None,
        imagelimit: None,
        tag: None,
        semantic_url: None,
        since4pass: None,
        unique_ips: None,
        archived: if is_op && subnum == 0 { Some(1) } else { None },
        archived_on: None,
        archive_thumb_url,
        archive_media_url,
        archive_source_domain: None,
        archive_media_unavailable,
        quote_targets,
        attachments: Vec::new(),
        site_id: Some(super::endpoint::SiteId::four_chan()),
        origin_board: Some(board.trim().trim_matches('/').to_ascii_lowercase()),
        flag_url_override: None,
    };
    post.stamp_context(&super::endpoint::SiteId::four_chan(), board, thread_num);

    Some((post, thread_num))
}

/// Parses a FoolFuuka `/_/api/chan/thread/?board=<board>&num=<thread_no>` JSON payload into a [`Thread`](super::post::Thread).
pub fn parse_foolfuuka_thread_response(
    raw_json: &str,
    board: &str,
    requested_thread_no: u64,
    source_domain: &str,
    any_files_archive_for_board: bool,
) -> Result<super::post::Thread, super::ApiError> {
    let root: serde_json::Value = serde_json::from_str(raw_json)?;
    let serde_json::Value::Object(root_map) = root else {
        return Err(super::ApiError::InvalidFormat(
            "Expected JSON object from FoolFuuka thread endpoint".to_string(),
        ));
    };

    if let Some(err_msg) = json_nonempty_str(root_map.get("error")) {
        return Err(super::ApiError::NotFound(err_msg));
    }

    let thread_entry = root_map
        .get(&requested_thread_no.to_string())
        .or_else(|| root_map.values().next())
        .and_then(|v| v.as_object())
        .ok_or_else(|| {
            super::ApiError::NotFound(format!(
                "Thread /{board}/{requested_thread_no} not present in FoolFuuka response"
            ))
        })?;

    let mut posts = Vec::new();
    if let Some(op_obj) = thread_entry.get("op").and_then(|v| v.as_object())
        && let Some((mut op_post, _)) = parse_foolfuuka_post_object(
            op_obj,
            board,
            requested_thread_no,
            any_files_archive_for_board,
        )
    {
        op_post.resto = 0;
        op_post.archived = Some(1);
        posts.push(op_post);
    }

    match thread_entry.get("posts") {
        Some(serde_json::Value::Object(posts_map)) => {
            for val in posts_map.values() {
                if let Some(p_obj) = val.as_object()
                    && let Some((mut p, _)) = parse_foolfuuka_post_object(
                        p_obj,
                        board,
                        requested_thread_no,
                        any_files_archive_for_board,
                    )
                {
                    if p.resto == 0 {
                        p.resto = requested_thread_no;
                    }
                    posts.push(p);
                }
            }
        }
        Some(serde_json::Value::Array(posts_arr)) => {
            for val in posts_arr {
                if let Some(p_obj) = val.as_object()
                    && let Some((mut p, _)) = parse_foolfuuka_post_object(
                        p_obj,
                        board,
                        requested_thread_no,
                        any_files_archive_for_board,
                    )
                {
                    if p.resto == 0 {
                        p.resto = requested_thread_no;
                    }
                    posts.push(p);
                }
            }
        }
        _ => {}
    }

    if posts.is_empty() {
        return Err(super::ApiError::NotFound(format!(
            "Thread /{board}/{requested_thread_no} contained zero posts on {source_domain}"
        )));
    }

    posts.sort_by_key(|p| (u8::from(!p.is_op()), p.no, p.subnum));
    posts.dedup_by_key(|p| (p.no, p.subnum));
    let clean_source = source_domain.trim();
    if !clean_source.is_empty() {
        for p in &mut posts {
            p.archive_source_domain = Some(clean_source.to_string());
        }
    }

    Ok(super::post::Thread {
        posts,
        external_archive_source: Some(source_domain.to_string()),
        external_archive_synced: true,
        ..Default::default()
    })
}

/// Resolved post and parent `thread_no` returned by FoolFuuka `/_/api/chan/post/`.
#[derive(Debug, Clone)]
pub struct FoolFuukaPostLookup {
    pub post: super::post::Post,
    pub thread_no: u64,
}

/// Parses a FoolFuuka `/_/api/chan/post/?board=<board>&num=<post_no>` JSON payload.
pub fn parse_foolfuuka_post_response(
    raw_json: &str,
    board: &str,
) -> Result<FoolFuukaPostLookup, super::ApiError> {
    let root: serde_json::Value = serde_json::from_str(raw_json)?;
    let serde_json::Value::Object(root_map) = root else {
        return Err(super::ApiError::InvalidFormat(
            "Expected JSON object from FoolFuuka post endpoint".to_string(),
        ));
    };

    if let Some(err_msg) = json_nonempty_str(root_map.get("error")) {
        return Err(super::ApiError::NotFound(err_msg));
    }

    let post_obj = if root_map.contains_key("num") {
        &root_map
    } else if let Some(inner) = root_map.get("post").and_then(|v| v.as_object()) {
        inner
    } else {
        return Err(super::ApiError::NotFound(
            "Post not found in FoolFuuka response".to_string(),
        ));
    };

    let (post, thread_no) = parse_foolfuuka_post_object(post_obj, board, 0, true).ok_or_else(|| {
        super::ApiError::InvalidFormat("Malformed post object in FoolFuuka response".to_string())
    })?;
    if thread_no == 0 {
        return Err(super::ApiError::InvalidFormat(
            "Missing thread_num in FoolFuuka post response".to_string(),
        ));
    }
    Ok(FoolFuukaPostLookup { post, thread_no })
}
