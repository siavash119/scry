use std::f64::consts::PI;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use regex::Regex;
use sha2::{Digest, Sha256};
use url::Url;

use super::endpoints::XEndpoints;

const TX_EPOCH_OFFSET_SECS: u64 = 1_682_924_400;
const TX_SIGNING_KEYWORD: &str = "obfiowerehiring";
const BOOTSTRAP_TTL: Duration = Duration::from_secs(3 * 3600);

pub fn is_cloudflare_challenge_html(status: u16, body: &str) -> bool {
    scry_plugin_sdk::http::is_cloudflare_challenge_response(status, None, None, body)
        || (body.contains("/cdn-cgi/challenge-platform/") && body.contains("__cf_chl_opt"))
}

#[derive(Debug, Clone)]
pub struct TransactionBootstrap {
    pub key_bytes: Vec<u8>,
    pub animation_key: String,
}

fn cubic_bezier_coord(a: f64, b: f64, m: f64) -> f64 {
    let om = 1.0 - m;
    3.0 * a * om * om * m + 3.0 * b * om * m * m + m * m * m
}

fn evaluate_cubic_curve(curves: [f64; 4], time: f64) -> f64 {
    if time <= 0.0 {
        let start_grad = if curves[0] > 0.0 {
            curves[1] / curves[0]
        } else if curves[1] == 0.0 && curves[2] > 0.0 {
            curves[3] / curves[2]
        } else {
            0.0
        };
        return start_grad * time;
    }
    if time >= 1.0 {
        let end_grad = if curves[2] < 1.0 {
            (curves[3] - 1.0) / (curves[2] - 1.0)
        } else if curves[2] == 1.0 && curves[0] < 1.0 {
            (curves[1] - 1.0) / (curves[0] - 1.0)
        } else {
            0.0
        };
        return 1.0 + end_grad * (time - 1.0);
    }

    let mut start = 0.0_f64;
    let mut end = 1.0_f64;
    let mut mid = 0.5_f64;
    for _ in 0..60 {
        mid = 0.5 * (start + end);
        let x_est = cubic_bezier_coord(curves[0], curves[2], mid);
        if (time - x_est).abs() < 1e-5 {
            return cubic_bezier_coord(curves[1], curves[3], mid);
        }
        if x_est < time {
            start = mid;
        } else {
            end = mid;
        }
    }
    cubic_bezier_coord(curves[1], curves[3], mid)
}

fn float_to_hex_stripped(value: f64) -> String {
    let abs_val = value.abs();
    if !abs_val.is_finite() || abs_val == 0.0 {
        return "0".to_string();
    }
    let mut int_part = abs_val.trunc() as u64;
    let mut frac = abs_val - (int_part as f64);
    let mut out = String::new();
    if int_part == 0 {
        out.push('0');
    } else {
        let mut digits = Vec::new();
        while int_part > 0 {
            let rem = (int_part % 16) as u32;
            digits.push(char::from_digit(rem, 16).unwrap_or('0'));
            int_part /= 16;
        }
        for ch in digits.into_iter().rev() {
            out.push(ch);
        }
    }
    let mut steps = 0;
    while frac > 0.0 && steps < 16 {
        frac *= 16.0;
        let digit = frac.trunc() as u32;
        frac -= f64::from(digit);
        out.push(char::from_digit(digit.min(15), 16).unwrap_or('0'));
        steps += 1;
    }
    out
}

fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

fn extract_site_verification_key(html: &str) -> Option<Vec<u8>> {
    let doc = scraper::Html::parse_document(html);
    let sel = scraper::Selector::parse(r#"meta[name="twitter-site-verification"]"#).ok()?;
    let raw = doc
        .select(&sel)
        .find_map(|el| el.value().attr("content"))
        .map(str::trim)?;
    base64::engine::general_purpose::STANDARD
        .decode(raw)
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(raw))
        .ok()
        .filter(|b| b.len() >= 16)
}

fn extract_svg_frames(html: &str) -> Option<Vec<String>> {
    let doc = scraper::Html::parse_document(html);
    let mut frames = Vec::with_capacity(4);
    for idx in 0..4 {
        let sel = scraper::Selector::parse(&format!("[id=\"loading-x-anim-{idx}\"] path[d]")).ok()?;
        let second_d = doc
            .select(&sel)
            .nth(1)
            .and_then(|el| el.value().attr("d"))
            .map(str::to_string)?;
        frames.push(second_d);
    }
    Some(frames)
}

fn parse_svg_path_rows(d_attr: &str) -> Vec<Vec<i32>> {
    let start_byte = d_attr
        .char_indices()
        .nth(9)
        .map(|(b, _)| b)
        .unwrap_or(d_attr.len());
    let sliced = &d_attr[start_byte..];
    sliced
        .split('C')
        .map(|seg| {
            seg.split(|c: char| !c.is_ascii_digit() && c != '-')
                .filter(|tok| !tok.is_empty() && *tok != "-")
                .filter_map(|tok| tok.parse::<i32>().ok())
                .collect::<Vec<i32>>()
        })
        .filter(|row| row.len() >= 11)
        .collect()
}

pub fn extract_key_indices_from_js(script: &str) -> Option<(usize, Vec<usize>)> {
    let re = Regex::new(r"\(\w\[(\d{1,2})\],\s*16\)").ok()?;
    let nums: Vec<usize> = re
        .captures_iter(script)
        .filter_map(|c| c.get(1)?.as_str().parse::<usize>().ok())
        .collect();
    if nums.len() >= 2 {
        Some((nums[0], nums[1..4.min(nums.len())].to_vec()))
    } else {
        None
    }
}

fn compute_animation_key(
    key_bytes: &[u8],
    svg_frames: &[String],
    row_index: usize,
    key_bytes_indices: &[usize],
) -> Result<String, String> {
    let frame_idx = usize::from(*key_bytes.get(5).ok_or("key_bytes shorter than 6")? % 4);
    let d_str = svg_frames
        .get(frame_idx)
        .ok_or("missing selected loading-x-anim SVG")?;
    let rows = parse_svg_path_rows(d_str);
    if rows.is_empty() {
        return Err("SVG path contained zero valid cubic-bezier rows".to_string());
    }
    let raw_row_byte = *key_bytes
        .get(row_index)
        .ok_or("row_index out of bounds for key_bytes")?;
    let row_sel = usize::from(raw_row_byte % 16) % rows.len();
    let frame_row = &rows[row_sel];

    let mut prod = 1.0_f64;
    for &kb_idx in key_bytes_indices {
        let b = *key_bytes
            .get(kb_idx)
            .ok_or("key_bytes_index out of bounds for key_bytes")?;
        prod *= f64::from(b % 16);
    }
    let frame_time = js_round(prod / 10.0) * 10.0;
    let target_time = frame_time / 4096.0;

    let mut curves = [0.0_f64; 4];
    for (idx, slot) in curves.iter_mut().enumerate() {
        let raw_v = f64::from(frame_row[7 + idx]);
        let min_v = if idx % 2 == 1 { -1.0 } else { 0.0 };
        *slot = raw_v * (1.0 - min_v) / 255.0 + min_v;
    }

    let val = evaluate_cubic_curve(curves, target_time);
    let interp = |a: f64, b: f64| a * (1.0 - val) + b * val;

    let r = interp(f64::from(frame_row[0]), f64::from(frame_row[3]))
        .clamp(0.0, 255.0)
        .round() as u8;
    let g = interp(f64::from(frame_row[1]), f64::from(frame_row[4]))
        .clamp(0.0, 255.0)
        .round() as u8;
    let b = interp(f64::from(frame_row[2]), f64::from(frame_row[5]))
        .clamp(0.0, 255.0)
        .round() as u8;

    let max_deg = (f64::from(frame_row[6]) * 300.0 / 255.0 + 60.0).floor();
    let deg = interp(0.0, max_deg);
    let rad = deg * PI / 180.0;

    let matrix = [rad.cos(), -rad.sin(), rad.sin(), rad.cos()];
    let mut hex_out = format!("{r:x}{g:x}{b:x}");
    for m_val in matrix {
        let mut rounded = (m_val * 100.0).round() / 100.0;
        if rounded.abs() == 0.0 {
            rounded = 0.0;
        }
        hex_out.push_str(&float_to_hex_stripped(rounded));
    }
    hex_out.push_str("00");
    Ok(hex_out)
}

impl TransactionBootstrap {
    pub fn from_html_and_script(html: &str, script: &str) -> Result<Self, String> {
        let key_bytes = extract_site_verification_key(html)
            .ok_or_else(|| "missing <meta name=\"twitter-site-verification\">".to_string())?;
        let svg_frames = extract_svg_frames(html)
            .ok_or_else(|| "missing #loading-x-anim-0..3 SVG frames".to_string())?;
        let (row_index, key_indices) = extract_key_indices_from_js(script)
            .ok_or_else(|| "missing signing byte indices in JS bundle".to_string())?;
        let animation_key =
            compute_animation_key(&key_bytes, &svg_frames, row_index, &key_indices)?;
        Ok(Self {
            key_bytes,
            animation_key,
        })
    }

    pub fn generate_token_at(
        &self,
        method: &str,
        path: &str,
        unix_epoch_secs: u64,
        mask: u8,
    ) -> String {
        let clean_method = method.trim().to_ascii_uppercase();
        let clean_path = path.split('?').next().unwrap_or(path);
        let now_u32 = unix_epoch_secs.saturating_sub(TX_EPOCH_OFFSET_SECS) as u32;
        let payload = format!(
            "{clean_method}!{clean_path}!{now_u32}{TX_SIGNING_KEYWORD}{}",
            self.animation_key
        );
        let digest = Sha256::digest(payload.as_bytes());
        let time_bytes = now_u32.to_le_bytes();

        let mut out = Vec::with_capacity(1 + self.key_bytes.len() + 4 + 16 + 1);
        out.push(mask);
        for b in self
            .key_bytes
            .iter()
            .copied()
            .chain(time_bytes)
            .chain(digest[..16].iter().copied())
            .chain(std::iter::once(3u8))
        {
            out.push(b ^ mask);
        }
        base64::engine::general_purpose::STANDARD_NO_PAD.encode(&out)
    }

    pub fn generate_token(&self, method: &str, path: &str) -> String {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let epoch_secs = now.as_secs();
        let mask = ((now.subsec_nanos() ^ (epoch_secs as u32)) & 0xFF) as u8;
        let non_zero_mask = if mask == 0 { 0x5A } else { mask };
        self.generate_token_at(method, path, epoch_secs, non_zero_mask)
    }
}

fn resolve_script_url(base_url: &str, raw_ref: &str, abs_origin: &str) -> Option<String> {
    let trimmed = raw_ref.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return Some(trimmed.to_string());
    }
    if trimmed.starts_with("/responsive-web/") || trimmed.starts_with("/x-web/") {
        return Some(format!("{}{trimmed}", abs_origin.trim_end_matches('/')));
    }
    Url::parse(base_url)
        .ok()
        .and_then(|b| b.join(trimmed).ok())
        .map(|u| u.to_string())
}

fn discover_candidate_bundle_urls(html: &str, page_url: &str, endpoints: &XEndpoints) -> Vec<String> {
    let abs = endpoints.abs_origin.trim_end_matches('/');
    let mut urls = Vec::new();

    if let Ok(re_direct) = Regex::new(r#""ondemand\.s"\s*:\s*"([0-9a-f]{7,24})""#) {
        for cap in re_direct.captures_iter(html) {
            if let Some(h) = cap.get(1) {
                urls.push(format!(
                    "{abs}/responsive-web/client-web/ondemand.s.{}a.js",
                    h.as_str()
                ));
            }
        }
    }

    if let Ok(re_idx) = Regex::new(r#"(\d+)\s*:\s*"ondemand\.s""#) {
        for cap in re_idx.captures_iter(html) {
            if let Some(chunk_id) = cap.get(1) {
                let pat = format!(r#"{}\s*:\s*"([0-9a-f]{{7,24}})""#, chunk_id.as_str());
                if let Ok(re_hash) = Regex::new(&pat)
                    && let Some(hcap) = re_hash.captures(html)
                    && let Some(h) = hcap.get(1)
                {
                    urls.push(format!(
                        "{abs}/responsive-web/client-web/ondemand.s.{}a.js",
                        h.as_str()
                    ));
                }
            }
        }
    }

    if let Ok(re_script) = Regex::new(r#"<script[^>]*\bsrc=["']([^"']+\.js)["']"#) {
        for cap in re_script.captures_iter(html) {
            if let Some(src) = cap.get(1)
                && let Some(resolved) = resolve_script_url(page_url, src.as_str(), abs)
                && !urls.contains(&resolved)
            {
                urls.push(resolved);
            }
        }
    }

    urls
}

fn extract_js_imports(js_source: &str, current_url: &str, abs_origin: &str) -> Vec<String> {
    let mut imports = Vec::new();
    let patterns = [
        r#"import\s*\(\s*["']([^"']+\.js)["']\s*\)"#,
        r#"import\s+(?:[^"']+from\s+)?["']([^"']+\.js)["']"#,
        r#"["']([^"']*sign\.o[^"']*\.js)["']"#,
    ];
    for pat in patterns {
        if let Ok(re) = Regex::new(pat) {
            for cap in re.captures_iter(js_source) {
                if let Some(m) = cap.get(1)
                    && let Some(resolved) = resolve_script_url(current_url, m.as_str(), abs_origin)
                    && !imports.contains(&resolved)
                {
                    imports.push(resolved);
                }
            }
        }
    }
    // Prioritize `sign.o` modules first!
    imports.sort_by_key(|u| usize::from(!u.contains("sign.o")));
    imports
}

#[derive(Clone, Default)]
pub struct XTransactionSigner {
    cached: Arc<RwLock<Option<(TransactionBootstrap, Instant)>>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignerError {
    CloudflareChallenge(String),
    BootstrapFailed(String),
}

impl XTransactionSigner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn invalidate(&self) {
        if let Ok(mut g) = self.cached.write() {
            *g = None;
        }
    }

    pub async fn sign_request(
        &self,
        http: &reqwest::Client,
        endpoints: &XEndpoints,
        method: &str,
        path: &str,
        is_sandboxed: bool,
    ) -> Result<String, SignerError> {
        if let Ok(guard) = self.cached.read()
            && let Some((ref boot, fetched_at)) = *guard
            && fetched_at.elapsed() < BOOTSTRAP_TTL
        {
            return Ok(boot.generate_token(method, path));
        }

        let boot = self.fetch_bootstrap(http, endpoints, is_sandboxed).await?;
        let token = boot.generate_token(method, path);
        if let Ok(mut guard) = self.cached.write() {
            *guard = Some((boot, Instant::now()));
        }
        Ok(token)
    }

    async fn fetch_bootstrap(
        &self,
        http: &reqwest::Client,
        endpoints: &XEndpoints,
        is_sandboxed: bool,
    ) -> Result<TransactionBootstrap, SignerError> {
        let candidate_pages = [
            endpoints.web_home_url(),
            format!("{}/i/embed", endpoints.web_origin.trim_end_matches('/')),
        ];
        let abs = endpoints.abs_origin.trim_end_matches('/');
        let sandbox_loopback_only =
            is_sandboxed || scry_plugin_sdk::is_loopback_url(&endpoints.web_origin);

        let mut last_err = "unable to bootstrap x-client-transaction-id".to_string();
        for page_url in candidate_pages {
            let safe_page = scry_plugin_sdk::http::redact_url_for_log(&page_url);
            if sandbox_loopback_only && !scry_plugin_sdk::is_loopback_url(&page_url) {
                last_err = format!("Sandboxed signer refused non-loopback page URL {safe_page}");
                continue;
            }
            crate::client::log_x_request("GET", &safe_page);
            let resp = match http
                .get(&page_url)
                .header(
                    "Accept",
                    "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
                )
                .send()
                .await
            {
                Ok(r) => {
                    crate::client::log_x_response("GET", &safe_page, r.status());
                    r
                }
                Err(e) => {
                    crate::client::log_x_network_error("GET", &safe_page, &e);
                    let safe_err = scry_core::redact_proxy_error(&e.to_string(), "");
                    last_err = format!("GET {page_url} failed: {safe_err}");
                    continue;
                }
            };
            let status = resp.status().as_u16();
            let html = match crate::client::read_x_text_capped(
                resp,
                crate::client::X_MAX_TEXT_RESPONSE_BYTES,
                &safe_page,
            )
            .await
            {
                Ok(t) => t,
                Err(e) => {
                    last_err = format!("reading {page_url} body failed: {e:?}");
                    continue;
                }
            };
            if is_cloudflare_challenge_html(status, &html) {
                return Err(SignerError::CloudflareChallenge(page_url));
            }
            if status >= 400 {
                last_err = format!("GET {page_url} returned HTTP {status}");
                continue;
            }
            if extract_site_verification_key(&html).is_none() || extract_svg_frames(&html).is_none()
            {
                last_err = format!("{page_url} missing verification meta or SVG frames");
                continue;
            }

            // Walk up to 2 hops across discovered bundles (`ondemand.s` or `x-web` Vite -> `sign.o`).
            let hop0_urls = discover_candidate_bundle_urls(&html, &page_url, endpoints);
            let mut visited = std::collections::HashSet::new();
            let mut frontier = hop0_urls;

            for hop in 0..=2 {
                let mut next_frontier = Vec::new();
                for bundle_url in frontier {
                    if !visited.insert(bundle_url.clone()) {
                        continue;
                    }
                    if sandbox_loopback_only && !scry_plugin_sdk::is_loopback_url(&bundle_url) {
                        continue;
                    }
                    let safe_bundle = scry_plugin_sdk::http::redact_url_for_log(&bundle_url);
                    crate::client::log_x_request("GET", &safe_bundle);
                    let js_resp = match http.get(&bundle_url).send().await {
                        Ok(r) => {
                            crate::client::log_x_response("GET", &safe_bundle, r.status());
                            r
                        }
                        Err(e) => {
                            crate::client::log_x_network_error("GET", &safe_bundle, &e);
                            continue;
                        }
                    };
                    if !js_resp.status().is_success() {
                        continue;
                    }
                    let Ok(js_text) = crate::client::read_x_text_capped(
                        js_resp,
                        crate::client::X_MAX_TEXT_RESPONSE_BYTES,
                        &safe_bundle,
                    )
                    .await
                    else {
                        continue;
                    };
                    if extract_key_indices_from_js(&js_text).is_some()
                        && let Ok(boot) = TransactionBootstrap::from_html_and_script(&html, &js_text)
                    {
                        tracing::info!(
                            bundle = %bundle_url,
                            "bootstrapped x-client-transaction-id signer"
                        );
                        return Ok(boot);
                    }
                    if hop < 2 {
                        for child_url in extract_js_imports(&js_text, &bundle_url, abs) {
                            if !visited.contains(&child_url) && !next_frontier.contains(&child_url)
                            {
                                next_frontier.push(child_url);
                            }
                        }
                    }
                }
                next_frontier.sort_by_key(|u| usize::from(!u.contains("sign.o")));
                frontier = next_frontier;
                if frontier.is_empty() {
                    break;
                }
            }
            last_err = format!("no signing indices found in bundles linked from {page_url}");
        }

        tracing::warn!(error = %last_err, "x-client-transaction-id bootstrap failed");
        Err(SignerError::BootstrapFailed(last_err))
    }
}
