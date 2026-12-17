use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::endpoints::XEndpoints;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphQlOperationSpec {
    pub operation_name: String,
    pub query_id: String,
    pub features: BTreeMap<String, bool>,
    pub field_toggles: BTreeMap<String, bool>,
}

fn default_common_features() -> BTreeMap<String, bool> {
    let pairs = [
        ("rweb_tipjar_consumption_enabled", true),
        ("responsive_web_graphql_exclude_directive_enabled", true),
        ("verified_phone_label_enabled", false),
        ("creator_subscriptions_tweet_preview_api_enabled", true),
        ("responsive_web_graphql_timeline_navigation_enabled", true),
        ("responsive_web_graphql_skip_user_profile_image_extensions_enabled", false),
        ("communities_web_enable_tweet_community_results_fetch", true),
        ("c9s_tweet_anatomy_moderator_badge_enabled", true),
        ("articles_preview_enabled", true),
        ("responsive_web_edit_tweet_api_enabled", true),
        ("graphql_is_translatable_rweb_tweet_is_translatable_enabled", true),
        ("view_counts_everywhere_api_enabled", true),
        ("longform_notetweets_consumption_enabled", true),
        ("responsive_web_twitter_article_tweet_consumption_enabled", true),
        ("tweet_awards_web_tipping_enabled", false),
        ("creator_subscriptions_quote_tweet_preview_enabled", false),
        ("freedom_of_speech_not_reach_fetch_enabled", true),
        ("standardized_nudges_misinfo", true),
        ("tweet_with_visibility_results_prefer_gql_limited_actions_policy_enabled", true),
        ("rweb_video_timestamps_enabled", true),
        ("longform_notetweets_rich_text_read_enabled", true),
        ("longform_notetweets_inline_media_enabled", true),
        ("responsive_web_enhance_cards_enabled", false),
    ];
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

fn default_field_toggles() -> BTreeMap<String, bool> {
    let pairs = [
        ("withArticleRichContentState", true),
        ("withArticlePlainText", false),
        ("withGrokAnalyze", false),
        ("withDisallowedReplyControls", false),
    ];
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

pub fn compiled_baseline_operations() -> BTreeMap<String, GraphQlOperationSpec> {
    let common_features = default_common_features();
    let common_toggles = default_field_toggles();
    let baseline: &[(&str, &str)] = &[
        ("TweetDetail", "97JF30KziU00483E_8elBA"),
        ("TweetResultByRestId", "aFvUsJm2c-oDkJV75blV6g"),
        ("HomeTimeline", "DXmgQYmIft1oLP6vMkJixw"),
        ("HomeLatestTimeline", "SFxmNKWfN9ySJcXG_tjX8g"),
        ("UserByScreenName", "NimuplG1OB7Fd2btCLdBOw"),
        ("UserTweets", "QWF3SzpHmykQHsQMixG0cg"),
        ("UserTweetsAndReplies", "vMkJyzx1wdmvOeeNG0n6Wg"),
        ("UserMedia", "2tLOJWwGuCTytDrGBg8VwQ"),
        ("SearchTimeline", "flaR-PUMshxFWZWPNpq4zA"),
        ("Bookmarks", "qToeLeMs43Q8cr7tRYXmaQ"),
        ("ListLatestTweetsTimeline", "Pa45JvqZuKcW1plybfgBlQ"),
        ("ExplorePage", "kheAINB_4pzRDqkzG3K-ng"),
        ("GenericTimelineById", "LZfAdxTdN4K0_0_25372Uw"),
        ("CreateTweet", "SiM_cAu83R0wnrpmKQQSEw"),
        ("CreateNoteTweet", "iCUB42lIfXf9qPKctjE5rQ"),
        ("DeleteTweet", "VaenaVgh5q5ih7kvyVjgtg"),
        ("FavoriteTweet", "lI07N6Otwv1PhnEgXILM7A"),
        ("UnfavoriteTweet", "ZYKSe-w7KEslx3JhSIk5LA"),
        ("CreateRetweet", "ojPdsZsimiJrUGLR1sjUtA"),
        ("DeleteRetweet", "iQtK4dl5hBmXewYZuEOKVw"),
        ("CreateBookmark", "aoDbu3RHznuiSkQ9aNM67Q"),
        ("DeleteBookmark", "Wlmlj2-xzyS1GN3a6cj-mQ"),
    ];

    let mut map = BTreeMap::new();
    for &(op_name, qid) in baseline {
        map.insert(
            op_name.to_string(),
            GraphQlOperationSpec {
                operation_name: op_name.to_string(),
                query_id: qid.to_string(),
                features: common_features.clone(),
                field_toggles: common_toggles.clone(),
            },
        );
    }
    map
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PersistedOpsCache {
    pub operations: BTreeMap<String, GraphQlOperationSpec>,
}

#[derive(Debug)]
struct GraphQlOpsInner {
    ops: BTreeMap<String, GraphQlOperationSpec>,
    cache_path: Option<PathBuf>,
}

#[derive(Clone)]
pub struct GraphQlOpsRegistry {
    inner: Arc<RwLock<GraphQlOpsInner>>,
}

impl Default for GraphQlOpsRegistry {
    fn default() -> Self {
        Self::load_or_default(None)
    }
}

fn parse_quoted_list(raw: &str) -> Vec<String> {
    let Ok(re) = Regex::new(r#"["']([A-Za-z0-9_]+)["']"#) else {
        return Vec::new();
    };
    re.captures_iter(raw)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
        .collect()
}

fn extract_feature_defaults_from_html(html: &str) -> BTreeMap<String, bool> {
    let mut out = BTreeMap::new();
    let Ok(re) = Regex::new(r#""([A-Za-z0-9_]+)"\s*:\s*\{\s*"value"\s*:\s*(true|false)"#) else {
        return out;
    };
    for cap in re.captures_iter(html) {
        if let (Some(k), Some(v)) = (cap.get(1), cap.get(2)) {
            out.insert(k.as_str().to_string(), v.as_str() == "true");
        }
    }
    out
}

impl GraphQlOpsRegistry {
    pub fn load_or_default(cache_path: Option<PathBuf>) -> Self {
        let mut ops = compiled_baseline_operations();
        if let Some(ref p) = cache_path
            && let Ok(raw) = std::fs::read_to_string(p)
            && let Ok(cached) = serde_json::from_str::<PersistedOpsCache>(&raw)
        {
            for (k, v) in cached.operations {
                ops.insert(k, v);
            }
        }
        Self {
            inner: Arc::new(RwLock::new(GraphQlOpsInner { ops, cache_path })),
        }
    }

    pub fn set_cache_path(&self, cache_path: Option<PathBuf>) {
        if let Ok(mut g) = self.inner.write() {
            g.cache_path = cache_path.clone();
            if let Some(ref p) = cache_path
                && let Ok(raw) = std::fs::read_to_string(p)
                && let Ok(cached) = serde_json::from_str::<PersistedOpsCache>(&raw)
            {
                for (k, v) in cached.operations {
                    g.ops.insert(k, v);
                }
            }
        }
    }

    pub fn get(&self, operation_name: &str) -> Option<GraphQlOperationSpec> {
        let g = match self.inner.read() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        g.ops.get(operation_name).cloned()
    }

    fn persist_if_allowed(&self, is_private: bool) {
        if is_private {
            return;
        }
        let (path_opt, payload_opt) = {
            let g = match self.inner.read() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            let Some(ref p) = g.cache_path else {
                return;
            };
            let cache_obj = PersistedOpsCache {
                operations: g.ops.clone(),
            };
            (Some(p.clone()), serde_json::to_string_pretty(&cache_obj).ok())
        };
        if let (Some(path), Some(json)) = (path_opt, payload_opt) {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, json);
        }
    }

    /// Parses `"The following features cannot be null: foo, bar"` error messages and inserts
    /// `false` defaults for any missing feature keys.
    pub fn apply_missing_features_error(
        &self,
        operation_name: &str,
        error_body: &str,
        is_private: bool,
    ) -> bool {
        let marker = "The following features cannot be null:";
        let Some(pos) = error_body.find(marker) else {
            return false;
        };
        let tail = &error_body[pos + marker.len()..];
        let end = tail.find(['"', '}', '\n']).unwrap_or(tail.len());
        let keys: Vec<String> = tail[..end]
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
            .collect();
        if keys.is_empty() {
            return false;
        }

        let mut changed = false;
        {
            let mut g = match self.inner.write() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if let Some(spec) = g.ops.get_mut(operation_name) {
                for key in keys {
                    if let std::collections::btree_map::Entry::Vacant(e) = spec.features.entry(key)
                    {
                        e.insert(false);
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.persist_if_allowed(is_private);
        }
        changed
    }

    /// Scrapes X's web HTML + JS bundles (`responsive-web` webpack descriptors and `x-web` Relay
    /// descriptors + `window.__INITIAL_STATE__` feature defaults) and persists updates to
    /// `<plugin_data_dir>/graphql_ops_cache.json` (when `!is_private`).
    pub async fn refresh_from_web_bundles(
        &self,
        http: &reqwest::Client,
        endpoints: &XEndpoints,
        is_private: bool,
        is_sandboxed: bool,
    ) -> Result<usize, String> {
        let pages = [
            endpoints.web_home_url(),
            format!("{}/i/embed", endpoints.web_origin.trim_end_matches('/')),
        ];
        let abs = endpoints.abs_origin.trim_end_matches('/');
        let script_re =
            Regex::new(r#"<script[^>]*\bsrc=["']([^"']+\.js)["']"#).map_err(|e| e.to_string())?;
        let webpack_re = Regex::new(
            r#"\{[^{}]*queryId:\s*["']([^"']+)["'],\s*operationName:\s*["']([^"']+)["'],\s*operationType:\s*["'][^"']+["'],\s*metadata:\s*\{\s*featureSwitches:\s*\[(.*?)\],\s*fieldToggles:\s*\[(.*?)\]\s*\}\s*\}"#,
        )
        .map_err(|e| e.to_string())?;
        let relay_re = Regex::new(
            r#"params:\{id:[`"']([^`"']+)[`"'].+?name:[`"']([^`"']+)[`"'].+?operationKind:[`"']"#,
        )
        .map_err(|e| e.to_string())?;

        let mut feature_defaults = BTreeMap::new();
        let mut bundle_urls = Vec::new();

        let sandbox_loopback_only =
            is_sandboxed || scry_plugin_sdk::is_loopback_url(&endpoints.web_origin);
        for page_url in pages {
            if sandbox_loopback_only && !scry_plugin_sdk::is_loopback_url(&page_url) {
                continue;
            }
            let safe_page = scry_plugin_sdk::http::redact_url_for_log(&page_url);
            crate::client::log_x_request("GET", &safe_page);
            let resp = match http.get(&page_url).send().await {
                Ok(r) => {
                    crate::client::log_x_response("GET", &safe_page, r.status());
                    r
                }
                Err(e) => {
                    crate::client::log_x_network_error("GET", &safe_page, &e);
                    continue;
                }
            };
            if !resp.status().is_success() {
                continue;
            }
            let Ok(html) = crate::client::read_x_text_capped(
                resp,
                crate::client::X_MAX_TEXT_RESPONSE_BYTES,
                &safe_page,
            )
            .await
            else {
                continue;
            };
            for (k, v) in extract_feature_defaults_from_html(&html) {
                feature_defaults.insert(k, v);
            }
            for cap in script_re.captures_iter(&html) {
                if let Some(m) = cap.get(1) {
                    let raw = m.as_str().trim();
                    let resolved = if raw.starts_with("http://") || raw.starts_with("https://") {
                        Some(raw.to_string())
                    } else if raw.starts_with("/responsive-web/") || raw.starts_with("/x-web/") {
                        // In loopback tests `abs_origin == web_origin`; in prod `/responsive-web/` lives on `abs.twimg.com`.
                        Some(format!("{abs}{raw}"))
                    } else {
                        url::Url::parse(&page_url)
                            .ok()
                            .and_then(|b| b.join(raw).ok())
                            .map(|u| u.to_string())
                    };
                    if let Some(u) = resolved
                        && !bundle_urls.contains(&u)
                    {
                        bundle_urls.push(u);
                    }
                }
            }
        }

        struct DiscoveredOpDescriptor {
            op_name: String,
            query_id: String,
            feature_switches: Option<Vec<String>>,
            field_toggles: Option<Vec<String>>,
        }

        let mut updated_count = 0usize;
        let mut discovered: Vec<DiscoveredOpDescriptor> = Vec::new();

        for bundle_url in bundle_urls {
            if sandbox_loopback_only && !scry_plugin_sdk::is_loopback_url(&bundle_url) {
                continue;
            }
            let safe_bundle = scry_plugin_sdk::http::redact_url_for_log(&bundle_url);
            crate::client::log_x_request("GET", &safe_bundle);
            let resp = match http.get(&bundle_url).send().await {
                Ok(r) => {
                    crate::client::log_x_response("GET", &safe_bundle, r.status());
                    r
                }
                Err(e) => {
                    crate::client::log_x_network_error("GET", &safe_bundle, &e);
                    continue;
                }
            };
            if !resp.status().is_success() {
                continue;
            };
            let Ok(js) = crate::client::read_x_text_capped(
                resp,
                crate::client::X_MAX_TEXT_RESPONSE_BYTES,
                &safe_bundle,
            )
            .await
            else {
                continue;
            };

            for cap in webpack_re.captures_iter(&js) {
                let (Some(qid), Some(op_name)) = (cap.get(1), cap.get(2)) else {
                    continue;
                };
                let f_switches = cap.get(3).map(|m| parse_quoted_list(m.as_str()));
                let f_toggles = cap.get(4).map(|m| parse_quoted_list(m.as_str()));
                discovered.push(DiscoveredOpDescriptor {
                    op_name: op_name.as_str().to_string(),
                    query_id: qid.as_str().to_string(),
                    feature_switches: f_switches,
                    field_toggles: f_toggles,
                });
            }

            for cap in relay_re.captures_iter(&js) {
                if let (Some(qid), Some(op_name)) = (cap.get(1), cap.get(2)) {
                    discovered.push(DiscoveredOpDescriptor {
                        op_name: op_name.as_str().to_string(),
                        query_id: qid.as_str().to_string(),
                        feature_switches: None,
                        field_toggles: None,
                    });
                }
            }
        }

        {
            let mut g = match self.inner.write() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            for desc in discovered {
                let DiscoveredOpDescriptor {
                    op_name,
                    query_id: qid,
                    feature_switches: f_switches,
                    field_toggles: f_toggles,
                } = desc;
                let entry = g
                    .ops
                    .entry(op_name.clone())
                    .or_insert_with(|| GraphQlOperationSpec {
                        operation_name: op_name.clone(),
                        query_id: qid.clone(),
                        features: default_common_features(),
                        field_toggles: default_field_toggles(),
                    });
                entry.query_id = qid;
                if let Some(switches) = f_switches {
                    let mut fmap = BTreeMap::new();
                    for sw in switches {
                        let val = feature_defaults.get(&sw).copied().unwrap_or(false);
                        fmap.insert(sw, val);
                    }
                    entry.features = fmap;
                } else {
                    for (fk, fv) in &feature_defaults {
                        if entry.features.contains_key(fk) {
                            entry.features.insert(fk.clone(), *fv);
                        }
                    }
                }
                if let Some(toggles) = f_toggles {
                    let mut tmap = BTreeMap::new();
                    for tg in toggles {
                        let val = entry.field_toggles.get(&tg).copied().unwrap_or(false);
                        tmap.insert(tg, val);
                    }
                    entry.field_toggles = tmap;
                }
                updated_count += 1;
            }
        }

        if updated_count > 0 {
            tracing::info!(
                updated_count,
                "refreshed X GraphQL operation descriptors from web bundles"
            );
            self.persist_if_allowed(is_private);
        }
        Ok(updated_count)
    }
}
