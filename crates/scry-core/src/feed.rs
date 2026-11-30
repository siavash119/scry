use std::borrow::Cow;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::tab::TabId;
use crate::universal_card::CardMediaTileKind;

/// Typed media resource identifier distinguishing on-disk archive/cache files (`Disk`)
/// from RAM-only private-browsing media keys (`Ephemeral`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MediaKey {
    Disk(PathBuf),
    Ephemeral(String),
}

impl MediaKey {
    pub fn disk(path: impl Into<PathBuf>) -> Self {
        Self::Disk(path.into())
    }

    pub fn ephemeral(key: impl Into<String>) -> Self {
        Self::Ephemeral(key.into())
    }

    pub fn is_ephemeral(&self) -> bool {
        matches!(self, Self::Ephemeral(_))
    }

    pub fn as_disk_path(&self) -> Option<&Path> {
        match self {
            Self::Disk(p) => Some(p.as_path()),
            Self::Ephemeral(_) => None,
        }
    }

    pub fn as_ephemeral_key(&self) -> Option<&str> {
        match self {
            Self::Disk(_) => None,
            Self::Ephemeral(k) => Some(k.as_str()),
        }
    }

    pub fn extension(&self) -> Option<&str> {
        match self {
            Self::Disk(p) => p.extension().and_then(|e| e.to_str()),
            Self::Ephemeral(k) => Path::new(k).extension().and_then(|e| e.to_str()),
        }
    }

    pub fn exists_on_disk(&self) -> bool {
        self.as_disk_path().is_some_and(|p| p.exists())
    }
}

impl From<PathBuf> for MediaKey {
    fn from(path: PathBuf) -> Self {
        Self::Disk(path)
    }
}

impl From<&PathBuf> for MediaKey {
    fn from(path: &PathBuf) -> Self {
        Self::Disk(path.clone())
    }
}

impl From<&Path> for MediaKey {
    fn from(path: &Path) -> Self {
        Self::Disk(path.to_path_buf())
    }
}

impl From<&MediaKey> for MediaKey {
    fn from(key: &MediaKey) -> Self {
        key.clone()
    }
}

/// Display mode for a `Container` folder tab inside `BrowserShell`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ContainerViewMode {
    /// Automatically selects `PluginMerged` when all leaf descendants belong to a single plugin
    /// supporting custom merged views, `UnifiedFeed` when mixed plugins project `FeedItem`s, or
    /// `FolderOverview` otherwise.
    #[default]
    Auto,
    /// Delegates rendering to a single owning plugin's custom merged stream view.
    PluginMerged,
    /// Interleaves [`FeedItem`]s projected across one or more plugins chronologically.
    UnifiedFeed,
    /// Displays the structural folder list of descendant tabs.
    FolderOverview,
}

/// Default maximum thumbnail bounding box (`150px`, matching 4chan/8chan catalog & thread
/// thumbnails) used by `UnifiedFeed` side-by-side media cards.
pub const UNIFIED_FEED_THUMB_MAX_BOX: f32 = 150.0;

/// Media presentation layout for a [`FeedItem`] inside `UnifiedFeed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FeedMediaLayout {
    /// Stacked side-by-side `CardMedia` thumbnails to the left of body text (`150px` box,
    /// matching imageboard Merged Stream posts).
    #[default]
    SideBySideThumbs,
    /// `1`–`4` tile `CardMediaGrid` rendered below body text (matching `XPlugin` Merged Stream posts).
    PostBodyGrid,
}

/// Rich media attachment descriptor projected onto a [`FeedItem`] so `UnifiedFeed` renders
/// full-fidelity `150px` side-by-side thumbnails, `1`–`4` tile post-body media grids, inline
/// original-image expansion (`e` / `Alt+e` / `E`), `1:1` zoom (`z`), multi-attachment cycling
/// (`{` / `}`), video/GIF badges, and sensitive-media blur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FeedMediaAttachment {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<MediaKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_media: Option<MediaKey>,
    #[serde(default)]
    pub kind: CardMediaTileKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb_dims: Option<(u32, u32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub natural_dims: Option<(u32, u32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_info: Option<String>,
    #[serde(default)]
    pub sensitive_blurred: bool,
}

const fn default_feed_rule_enabled() -> bool {
    true
}

/// Action applied when a [`FeedFilterRule`] matches an item in `UnifiedFeed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeedFilterAction {
    #[default]
    Hide,
    CollapseStub,
}

impl FeedFilterAction {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Hide => "Hide",
            Self::CollapseStub => "Collapse Stub",
        }
    }
}

/// Persisted keyword, `#hashtag`, `@handle`, or `/regex/flags` filter rule for `UnifiedFeed`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FeedFilterRule {
    pub pattern: String,
    #[serde(default)]
    pub action: FeedFilterAction,
    #[serde(default = "default_feed_rule_enabled")]
    pub enabled: bool,
}

impl FeedFilterRule {
    pub fn new(pattern: impl Into<String>, action: FeedFilterAction) -> Self {
        Self {
            pattern: pattern.into().trim().to_string(),
            action,
            enabled: true,
        }
    }

    pub fn hide(pattern: impl Into<String>) -> Self {
        Self::new(pattern, FeedFilterAction::Hide)
    }

    pub fn collapse_stub(pattern: impl Into<String>) -> Self {
        Self::new(pattern, FeedFilterAction::CollapseStub)
    }

    pub fn summary_label(&self) -> String {
        self.pattern.trim().to_string()
    }

    pub fn to_rule_line(&self) -> String {
        let pat = self.pattern.trim();
        let action_tok = match self.action {
            FeedFilterAction::Hide => "hide",
            FeedFilterAction::CollapseStub => "stub",
        };
        if self.enabled {
            format!("{pat}; {action_tok}")
        } else {
            format!("# disabled: {pat}; {action_tok}")
        }
    }
}

fn parse_feed_action_token(raw: &str) -> Option<FeedFilterAction> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "hide" => Some(FeedFilterAction::Hide),
        "stub" | "collapse" | "collapse_stub" | "collapse stub" => {
            Some(FeedFilterAction::CollapseStub)
        }
        _ => None,
    }
}

fn split_feed_rule_body(body: &str) -> (&str, FeedFilterAction) {
    if let Some((left, right)) = body.rsplit_once(';')
        && let Some(act) = parse_feed_action_token(right)
    {
        return (left.trim(), act);
    }
    if let Some((left, right)) = body.split_once(';')
        && let Some(act) = parse_feed_action_token(left)
        && !right.trim().is_empty()
    {
        return (right.trim(), act);
    }
    (body.trim(), FeedFilterAction::Hide)
}

/// Formats [`FeedFilterRule`]s into bulk-editable hybrid filter syntax (`pattern; hide|stub` and
/// `# disabled: ...` for paused rules).
pub fn format_feed_filter_rules_text(rules: &[FeedFilterRule]) -> String {
    rules
        .iter()
        .filter(|r| !r.pattern.trim().is_empty())
        .map(FeedFilterRule::to_rule_line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Parses bulk-editable hybrid filter lines (`# comments`, `# disabled: ...`, `/regex/flags; stub`,
/// `#hashtag; hide`, `@handle; stub`, or `keyword; hide`) into [`FeedFilterRule`]s.
pub fn parse_feed_filter_rules_text(raw: &str) -> Result<Vec<FeedFilterRule>, String> {
    let mut out = Vec::new();
    for (idx, raw_line) in raw.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (enabled, body) = if let Some(after_hash) = trimmed.strip_prefix('#') {
            let after_ws = after_hash.trim_start();
            if let Some(rest) = after_ws
                .get(..9)
                .filter(|p| p.eq_ignore_ascii_case("disabled:"))
                .and_then(|_| after_ws.get(9..))
            {
                (false, rest.trim())
            } else if after_hash.is_empty() || after_hash.starts_with(char::is_whitespace) {
                continue;
            } else {
                (true, trimmed)
            }
        } else {
            (true, trimmed)
        };

        let (pattern_part, action) = split_feed_rule_body(body);
        if pattern_part.is_empty() {
            return Err(format!("Line {line_no}: filter pattern cannot be empty."));
        }
        if let Some((pat, flags)) = parse_slash_query(pattern_part) {
            let ci = !flags.contains('c');
            if CompiledRegex::compile_with_case(pat, ci).is_err() {
                return Err(format!("Line {line_no}: invalid regular expression /{pat}/{flags}."));
            }
        } else if pattern_part.starts_with('/') {
            return Err(format!(
                "Line {line_no}: invalid or unclosed /regex/flags syntax in '{pattern_part}'."
            ));
        }
        let mut rule = FeedFilterRule::new(pattern_part, action);
        rule.enabled = enabled;
        out.push(rule);
    }
    Ok(out)
}

/// Embedded quoted-post preview card projected onto a [`FeedItem`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FeedQuotedCard {
    pub author_label: String,
    pub body_text: String,
    #[serde(default)]
    pub target_url: String,
}

/// Domain-neutral chronological stream entry projected by a `ViewPlugin` so `Container` folders
/// spanning multiple heterogeneous plugins (`4chan`, `x.com`, `youtube.com`, `notes`) can render
/// a unified interleaved timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FeedItem {
    pub id: String,
    pub plugin_id: String,
    pub plugin_badge: String,
    pub source_tab_id: TabId,
    pub source_label: String,
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle_or_subtitle: Option<String>,
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub header_badges: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sub_headers: Vec<String>,
    pub body_summary: String,
    pub timestamp_unix: i64,
    pub timestamp_display: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_path: Option<MediaKey>,
    #[serde(default)]
    pub media_layout: FeedMediaLayout,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<FeedMediaAttachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quoted_card: Option<Box<FeedQuotedCard>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub footer_badges: Vec<String>,
    pub is_unread: bool,
    pub is_highlighted: bool,
    pub target_url: String,
}

impl FeedItem {
    /// Returns the rich [`FeedMediaAttachment`] list when populated, or synthesizes a single
    /// image attachment from legacy `thumbnail_path` when `media` is empty.
    pub fn effective_media(&self) -> Cow<'_, [FeedMediaAttachment]> {
        if !self.media.is_empty() {
            Cow::Borrowed(self.media.as_slice())
        } else if let Some(ref thumb) = self.thumbnail_path {
            Cow::Owned(vec![FeedMediaAttachment {
                thumbnail: Some(thumb.clone()),
                full_media: Some(thumb.clone()),
                kind: CardMediaTileKind::Image,
                ..FeedMediaAttachment::default()
            }])
        } else {
            Cow::Borrowed(&[])
        }
    }

    /// Returns `true` when this feed item carries at least one rich attachment or legacy `thumbnail_path`.
    pub fn has_media(&self) -> bool {
        !self.media.is_empty() || self.thumbnail_path.is_some()
    }

    /// Returns the number of media attachments (`0..=N`) available on this feed item.
    pub fn media_count(&self) -> usize {
        if !self.media.is_empty() {
            self.media.len()
        } else {
            usize::from(self.thumbnail_path.is_some())
        }
    }
    /// Computes a deterministic 64-bit FNV-1a key strictly below
    /// [`crate::virtual_stream::VIRTUAL_STREAM_SENTINEL_START`] for keyed widget-tree recycling
    /// and layout measurement caching.
    pub fn stable_u64_key(&self) -> u64 {
        const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
        const FNV_PRIME: u64 = 0x0100_0000_01b3;

        let mut h = FNV_OFFSET;
        for b in self.plugin_id.as_bytes() {
            h ^= u64::from(*b);
            h = h.wrapping_mul(FNV_PRIME);
        }
        h ^= 0xff;
        h = h.wrapping_mul(FNV_PRIME);
        for b in self.source_tab_id.to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(FNV_PRIME);
        }
        h ^= 0xff;
        h = h.wrapping_mul(FNV_PRIME);
        for b in self.id.as_bytes() {
            h ^= u64::from(*b);
            h = h.wrapping_mul(FNV_PRIME);
        }
        crate::virtual_stream::clamp_stream_item_key(h)
    }

    /// Returns `true` when `query` (trimmed, non-empty) matches this item's `title`, `author`,
    /// `body_summary`, or `source_label` as a case-insensitive regular expression, falling back
    /// gracefully to case-insensitive literal substring matching if `query` is not valid regex syntax.
    pub fn matches_query(&self, query: &str) -> bool {
        let Some(matcher) = FeedQueryMatcher::compile(query) else {
            return false;
        };
        matcher.matches_item(self)
    }
}

enum FeedQueryMatcher {
    Regex(CompiledRegex),
    LiteralLower(String),
}

fn parse_slash_query(raw: &str) -> Option<(&str, &str)> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('/') || trimmed.len() < 2 {
        return None;
    }
    let last_slash = trimmed.rfind('/')?;
    if last_slash == 0 {
        return None;
    }
    let pat = &trimmed[1..last_slash];
    let mut backslashes = 0usize;
    for ch in pat.chars().rev() {
        if ch == '\\' {
            backslashes += 1;
        } else {
            break;
        }
    }
    if pat.is_empty() || !backslashes.is_multiple_of(2) {
        return None;
    }
    let flags = &trimmed[last_slash + 1..];
    if !flags
        .chars()
        .all(|c| matches!(c, 'i' | 'm' | 's' | 'u' | 'c' | 'x'))
    {
        return None;
    }
    Some((pat, flags))
}

fn has_nfa_metachar(s: &str) -> bool {
    s.bytes().any(|b| {
        matches!(
            b,
            b'.' | b'*'
                | b'+'
                | b'?'
                | b'^'
                | b'$'
                | b'('
                | b')'
                | b'['
                | b']'
                | b'{'
                | b'}'
                | b'|'
                | b'\\'
        )
    })
}

impl FeedQueryMatcher {
    fn compile(query: &str) -> Option<Self> {
        let needle = query.trim();
        if needle.is_empty() {
            return None;
        }
        if let Some((pat, flags)) = parse_slash_query(needle)
            && (!flags.is_empty() || has_nfa_metachar(pat))
        {
            let ci = !flags.contains('c');
            return match CompiledRegex::compile_with_case(pat, ci) {
                Ok(re) => Some(Self::Regex(re)),
                Err(()) => Some(Self::LiteralLower(pat.to_lowercase())),
            };
        }
        match CompiledRegex::compile_case_insensitive(needle) {
            Ok(re) => Some(Self::Regex(re)),
            Err(()) => Some(Self::LiteralLower(needle.to_lowercase())),
        }
    }

    fn matches_str(&self, haystack: &str) -> bool {
        match self {
            Self::Regex(re) => re.is_match(haystack),
            Self::LiteralLower(lit) => contains_case_insensitive_lower(haystack, lit),
        }
    }

    fn matches_item(&self, item: &FeedItem) -> bool {
        item.title.as_deref().is_some_and(|t| self.matches_str(t))
            || item.author.as_deref().is_some_and(|a| self.matches_str(a))
            || item
                .handle_or_subtitle
                .as_deref()
                .is_some_and(|h| self.matches_str(h))
            || self.matches_str(&item.body_summary)
            || self.matches_str(&item.source_label)
    }
}

fn contains_case_insensitive_lower(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return false;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let h_bytes = haystack.as_bytes();
        let n_bytes = needle_lower.as_bytes();
        if n_bytes.len() > h_bytes.len() {
            return false;
        }
        return h_bytes
            .windows(n_bytes.len())
            .any(|win| win.eq_ignore_ascii_case(n_bytes));
    }
    haystack.to_lowercase().contains(needle_lower)
}

/// Returns the ascending indices of all [`FeedItem`]s in `items` matching `query` (case-insensitive
/// regex with literal-substring fallback on invalid regex syntax) across `title`, `author`,
/// `body_summary`, and `source_label`.
pub fn matching_feed_item_indices(items: &[FeedItem], query: &str) -> Vec<usize> {
    let Some(matcher) = FeedQueryMatcher::compile(query) else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| matcher.matches_item(item).then_some(idx))
        .collect()
}

// --- Zero-dependency, linear-time Thompson NFA regex matcher for `scry-core` ---

const MAX_REGEX_STATES: usize = 2048;
const MAX_QUANTIFIER_REPEAT: usize = 128;

#[derive(Clone)]
enum ClassAtom {
    Single(char),
    Range(char, char),
    Digit(bool),
    Word(bool),
    Space(bool),
}

#[derive(Clone)]
enum CharMatcher {
    AnyNonNewline,
    Literal { ch: char, case_insensitive: bool },
    Digit(bool),
    Word(bool),
    Space(bool),
    Class {
        negated: bool,
        case_insensitive: bool,
        atoms: Vec<ClassAtom>,
    },
}

impl CharMatcher {
    fn matches(&self, c: char) -> bool {
        match self {
            Self::AnyNonNewline => c != '\n',
            Self::Literal {
                ch,
                case_insensitive,
            } => chars_eq(*ch, c, *case_insensitive),
            Self::Digit(pos) => c.is_ascii_digit() == *pos,
            Self::Word(pos) => is_word_char(c) == *pos,
            Self::Space(pos) => c.is_whitespace() == *pos,
            Self::Class {
                negated,
                case_insensitive,
                atoms,
            } => {
                let hit = atoms.iter().any(|atom| match atom {
                    ClassAtom::Single( target ) => chars_eq(*target, c, *case_insensitive),
                    ClassAtom::Range(lo, hi) => {
                        if *case_insensitive {
                            let cl = fold_char_lower(c);
                            let ll = fold_char_lower(*lo);
                            let hl = fold_char_lower(*hi);
                            (ll <= cl && cl <= hl) || (*lo <= c && c <= *hi)
                        } else {
                            *lo <= c && c <= *hi
                        }
                    }
                    ClassAtom::Digit(pos) => c.is_ascii_digit() == *pos,
                    ClassAtom::Word(pos) => is_word_char(c) == *pos,
                    ClassAtom::Space(pos) => c.is_whitespace() == *pos,
                });
                if *negated { !hit } else { hit }
            }
        }
    }
}

fn fold_char_lower(c: char) -> char {
    if c.is_ascii() {
        c.to_ascii_lowercase()
    } else {
        c.to_lowercase().next().unwrap_or(c)
    }
}

fn chars_eq(a: char, b: char, case_insensitive: bool) -> bool {
    if a == b {
        return true;
    }
    if !case_insensitive {
        return false;
    }
    if a.is_ascii() && b.is_ascii() {
        a.eq_ignore_ascii_case(&b)
    } else {
        fold_char_lower(a) == fold_char_lower(b)
    }
}

fn is_word_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

#[derive(Clone, Copy)]
enum AnchorKind {
    StartLine,
    EndLine,
    WordBoundary(bool),
}

#[derive(Clone)]
enum RegexAst {
    Empty,
    Anchor(AnchorKind),
    Char(CharMatcher),
    Seq(Vec<RegexAst>),
    Alt(Vec<RegexAst>),
    Repeat {
        node: Box<RegexAst>,
        min: usize,
        max: Option<usize>,
    },
}

struct RegexParser<'a> {
    chars: Vec<char>,
    pos: usize,
    case_insensitive: bool,
    _src: &'a str,
}

impl<'a> RegexParser<'a> {
    fn new(src: &'a str, case_insensitive: bool) -> Self {
        Self {
            chars: src.chars().collect(),
            pos: 0,
            case_insensitive,
            _src: src,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next_char(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn parse_all(&mut self) -> Result<RegexAst, ()> {
        let ast = self.parse_alt(false)?;
        if self.pos != self.chars.len() {
            return Err(());
        }
        Ok(ast)
    }

    fn parse_alt(&mut self, in_group: bool) -> Result<RegexAst, ()> {
        let mut branches = vec![self.parse_seq(in_group)?];
        while self.peek() == Some('|') {
            self.pos += 1;
            branches.push(self.parse_seq(in_group)?);
        }
        if branches.len() == 1 {
            Ok(branches.pop().unwrap_or(RegexAst::Empty))
        } else {
            Ok(RegexAst::Alt(branches))
        }
    }

    fn parse_seq(&mut self, in_group: bool) -> Result<RegexAst, ()> {
        let mut items: Vec<RegexAst> = Vec::new();
        while let Some(c) = self.peek() {
            match c {
                '|' => break,
                ')' => {
                    if in_group {
                        break;
                    }
                    return Err(());
                }
                '*' | '+' | '?' | '{' => return Err(()),
                '^' => {
                    self.pos += 1;
                    items.push(RegexAst::Anchor(AnchorKind::StartLine));
                }
                '$' => {
                    self.pos += 1;
                    items.push(RegexAst::Anchor(AnchorKind::EndLine));
                }
                '.' => {
                    self.pos += 1;
                    let atom = RegexAst::Char(CharMatcher::AnyNonNewline);
                    items.push(self.parse_quantifiers(atom)?);
                }
                '(' => {
                    if let Some(atom) = self.parse_group()? {
                        items.push(self.parse_quantifiers(atom)?);
                    }
                }
                '[' => {
                    let atom = self.parse_class()?;
                    items.push(self.parse_quantifiers(atom)?);
                }
                '\\' => {
                    self.pos += 1;
                    let esc = self.next_char().ok_or(())?;
                    let atom = match esc {
                        'A' => {
                            items.push(RegexAst::Anchor(AnchorKind::StartLine));
                            continue;
                        }
                        'z' | 'Z' => {
                            items.push(RegexAst::Anchor(AnchorKind::EndLine));
                            continue;
                        }
                        'b' => {
                            items.push(RegexAst::Anchor(AnchorKind::WordBoundary(true)));
                            continue;
                        }
                        'B' => {
                            items.push(RegexAst::Anchor(AnchorKind::WordBoundary(false)));
                            continue;
                        }
                        'd' => RegexAst::Char(CharMatcher::Digit(true)),
                        'D' => RegexAst::Char(CharMatcher::Digit(false)),
                        'w' => RegexAst::Char(CharMatcher::Word(true)),
                        'W' => RegexAst::Char(CharMatcher::Word(false)),
                        's' => RegexAst::Char(CharMatcher::Space(true)),
                        'S' => RegexAst::Char(CharMatcher::Space(false)),
                        'n' => RegexAst::Char(CharMatcher::Literal {
                            ch: '\n',
                            case_insensitive: false,
                        }),
                        'r' => RegexAst::Char(CharMatcher::Literal {
                            ch: '\r',
                            case_insensitive: false,
                        }),
                        't' => RegexAst::Char(CharMatcher::Literal {
                            ch: '\t',
                            case_insensitive: false,
                        }),
                        other => RegexAst::Char(CharMatcher::Literal {
                            ch: other,
                            case_insensitive: self.case_insensitive,
                        }),
                    };
                    items.push(self.parse_quantifiers(atom)?);
                }
                other => {
                    self.pos += 1;
                    let atom = RegexAst::Char(CharMatcher::Literal {
                        ch: other,
                        case_insensitive: self.case_insensitive,
                    });
                    items.push(self.parse_quantifiers(atom)?);
                }
            }
        }
        match items.len() {
            0 => Ok(RegexAst::Empty),
            1 => Ok(items.pop().unwrap_or(RegexAst::Empty)),
            _ => Ok(RegexAst::Seq(items)),
        }
    }

    fn parse_group(&mut self) -> Result<Option<RegexAst>, ()> {
        self.pos += 1; // consume '('
        let saved_ci = self.case_insensitive;
        if self.peek() == Some('?') {
            self.pos += 1;
            let mut local_ci = self.case_insensitive;
            let mut neg = false;
            let mut saw_flag = false;
            loop {
                match self.peek() {
                    Some(':') => {
                        self.pos += 1;
                        self.case_insensitive = local_ci;
                        let inner = self.parse_alt(true)?;
                        self.case_insensitive = saved_ci;
                        if self.next_char() != Some(')') {
                            return Err(());
                        }
                        return Ok(Some(inner));
                    }
                    Some(')') if saw_flag => {
                        self.pos += 1;
                        self.case_insensitive = local_ci;
                        return Ok(None);
                    }
                    Some('-') => {
                        neg = true;
                        saw_flag = true;
                        self.pos += 1;
                    }
                    Some('i') => {
                        local_ci = !neg;
                        saw_flag = true;
                        self.pos += 1;
                    }
                    _ => return Err(()),
                }
            }
        }
        let inner = self.parse_alt(true)?;
        self.case_insensitive = saved_ci;
        if self.next_char() != Some(')') {
            return Err(());
        }
        Ok(Some(inner))
    }

    fn parse_class(&mut self) -> Result<RegexAst, ()> {
        self.pos += 1; // consume '['
        let negated = if self.peek() == Some('^') {
            self.pos += 1;
            true
        } else {
            false
        };
        let mut atoms: Vec<ClassAtom> = Vec::new();
        let mut first = true;
        loop {
            let Some(c) = self.next_char() else {
                return Err(());
            };
            if c == ']' && !first {
                break;
            }
            first = false;
            let start_char = if c == '\\' {
                let esc = self.next_char().ok_or(())?;
                match esc {
                    'd' => {
                        atoms.push(ClassAtom::Digit(true));
                        continue;
                    }
                    'D' => {
                        atoms.push(ClassAtom::Digit(false));
                        continue;
                    }
                    'w' => {
                        atoms.push(ClassAtom::Word(true));
                        continue;
                    }
                    'W' => {
                        atoms.push(ClassAtom::Word(false));
                        continue;
                    }
                    's' => {
                        atoms.push(ClassAtom::Space(true));
                        continue;
                    }
                    'S' => {
                        atoms.push(ClassAtom::Space(false));
                        continue;
                    }
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    other => other,
                }
            } else {
                c
            };

            if self.peek() == Some('-') && self.chars.get(self.pos + 1).copied() != Some(']') {
                self.pos += 1; // consume '-'
                let end_raw = self.next_char().ok_or(())?;
                let end_char = if end_raw == '\\' {
                    match self.next_char().ok_or(())? {
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        other => other,
                    }
                } else {
                    end_raw
                };
                if start_char > end_char {
                    return Err(());
                }
                atoms.push(ClassAtom::Range(start_char, end_char));
            } else {
                atoms.push(ClassAtom::Single(start_char));
            }
        }
        Ok(RegexAst::Char(CharMatcher::Class {
            negated,
            case_insensitive: self.case_insensitive,
            atoms,
        }))
    }

    fn parse_quantifiers(&mut self, atom: RegexAst) -> Result<RegexAst, ()> {
        let (min, max) = match self.peek() {
            Some('*') => {
                self.pos += 1;
                (0, None)
            }
            Some('+') => {
                self.pos += 1;
                (1, None)
            }
            Some('?') => {
                self.pos += 1;
                (0, Some(1))
            }
            Some('{') => {
                self.pos += 1;
                let min = self.parse_decimal()?;
                let max = if self.peek() == Some(',') {
                    self.pos += 1;
                    if self.peek() == Some('}') {
                        None
                    } else {
                        Some(self.parse_decimal()?)
                    }
                } else {
                    Some(min)
                };
                if self.next_char() != Some('}') {
                    return Err(());
                }
                if min > MAX_QUANTIFIER_REPEAT {
                    return Err(());
                }
                if let Some(m) = max
                    && (m < min || m > MAX_QUANTIFIER_REPEAT)
                {
                    return Err(());
                }
                (min, max)
            }
            _ => return Ok(atom),
        };
        if self.peek() == Some('?') {
            self.pos += 1; // non-greedy modifier accepted cleanly by Thompson NFA
        }
        if matches!(self.peek(), Some('*' | '+' | '?' | '{')) {
            return Err(());
        }
        Ok(RegexAst::Repeat {
            node: Box::new(atom),
            min,
            max,
        })
    }

    fn parse_decimal(&mut self) -> Result<usize, ()> {
        let mut val = 0usize;
        let mut digits = 0usize;
        while let Some(c) = self.peek() {
            if let Some(d) = c.to_digit(10) {
                self.pos += 1;
                digits += 1;
                val = val.checked_mul(10).and_then(|v| v.checked_add(d as usize)).ok_or(())?;
            } else {
                break;
            }
        }
        if digits == 0 {
            Err(())
        } else {
            Ok(val)
        }
    }
}

#[derive(Clone)]
enum NfaState {
    Match,
    Split(usize, usize),
    Jump(usize),
    Anchor { kind: AnchorKind, out: usize },
    Consume { matcher: CharMatcher, out: usize },
}

struct CompiledRegex {
    states: Vec<NfaState>,
    start: usize,
}

impl CompiledRegex {
    fn compile_case_insensitive(pattern: &str) -> Result<Self, ()> {
        Self::compile_with_case(pattern, true)
    }

    fn compile_with_case(pattern: &str, case_insensitive: bool) -> Result<Self, ()> {
        let mut parser = RegexParser::new(pattern, case_insensitive);
        let ast = parser.parse_all()?;
        let mut compiler = NfaCompiler { states: Vec::new() };
        let match_state = compiler.push(NfaState::Match)?;
        let start = compiler.compile_node(&ast, match_state)?;
        Ok(Self {
            states: compiler.states,
            start,
        })
    }

    fn is_match(&self, haystack: &str) -> bool {
        let chars: Vec<char> = haystack.chars().collect();
        let n_states = self.states.len();
        let mut curr = Vec::with_capacity(n_states);
        let mut next = Vec::with_capacity(n_states);
        let mut visited = vec![0u32; n_states];
        let mut step_id = 1u32;

        for idx in 0..=chars.len() {
            step_id = step_id.wrapping_add(1);
            if step_id == 0 {
                visited.fill(0);
                step_id = 1;
            }
            // Move surviving threads + inject unanchored start state at every char boundary
            let prev_threads = std::mem::take(&mut curr);
            for st in prev_threads {
                self.add_epsilon(st, idx, &chars, step_id, &mut visited, &mut curr);
            }
            self.add_epsilon(self.start, idx, &chars, step_id, &mut visited, &mut curr);

            if curr.iter().any(|&s| matches!(self.states[s], NfaState::Match)) {
                return true;
            }
            let Some(&ch) = chars.get(idx) else {
                break;
            };
            next.clear();
            for &s in &curr {
                if let NfaState::Consume { ref matcher, out } = self.states[s]
                    && matcher.matches(ch)
                {
                    next.push(out);
                }
            }
            std::mem::swap(&mut curr, &mut next);
        }
        false
    }

    fn add_epsilon(
        &self,
        state: usize,
        char_idx: usize,
        chars: &[char],
        step_id: u32,
        visited: &mut [u32],
        list: &mut Vec<usize>,
    ) {
        if visited.get(state).copied() == Some(step_id) {
            return;
        }
        if let Some(slot) = visited.get_mut(state) {
            *slot = step_id;
        }
        match self.states.get(state) {
            Some(NfaState::Split(a, b)) => {
                self.add_epsilon(*a, char_idx, chars, step_id, visited, list);
                self.add_epsilon(*b, char_idx, chars, step_id, visited, list);
            }
            Some(NfaState::Jump(target)) => {
                self.add_epsilon(*target, char_idx, chars, step_id, visited, list);
            }
            Some(NfaState::Anchor { kind, out }) => {
                let ok = match kind {
                    AnchorKind::StartLine => {
                        char_idx == 0 || chars.get(char_idx.wrapping_sub(1)) == Some(&'\n')
                    }
                    AnchorKind::EndLine => {
                        char_idx == chars.len() || chars.get(char_idx) == Some(&'\n')
                    }
                    AnchorKind::WordBoundary(expect_boundary) => {
                        let prev_w = char_idx > 0
                            && chars
                                .get(char_idx - 1)
                                .is_some_and(|&c| is_word_char(c));
                        let next_w = chars.get(char_idx).is_some_and(|&c| is_word_char(c));
                        (prev_w != next_w) == *expect_boundary
                    }
                };
                if ok {
                    self.add_epsilon(*out, char_idx, chars, step_id, visited, list);
                }
            }
            Some(NfaState::Match | NfaState::Consume { .. }) => list.push(state),
            None => {}
        }
    }
}

struct NfaCompiler {
    states: Vec<NfaState>,
}

impl NfaCompiler {
    fn push(&mut self, state: NfaState) -> Result<usize, ()> {
        if self.states.len() >= MAX_REGEX_STATES {
            return Err(());
        }
        let id = self.states.len();
        self.states.push(state);
        Ok(id)
    }

    fn compile_node(&mut self, ast: &RegexAst, next: usize) -> Result<usize, ()> {
        match ast {
            RegexAst::Empty => Ok(next),
            RegexAst::Anchor(kind) => self.push(NfaState::Anchor {
                kind: *kind,
                out: next,
            }),
            RegexAst::Char(matcher) => self.push(NfaState::Consume {
                matcher: matcher.clone(),
                out: next,
            }),
            RegexAst::Seq(items) => {
                let mut cur_next = next;
                for item in items.iter().rev() {
                    cur_next = self.compile_node(item, cur_next)?;
                }
                Ok(cur_next)
            }
            RegexAst::Alt(branches) => {
                let mut iter = branches.iter().rev();
                let Some(last) = iter.next() else {
                    return Ok(next);
                };
                let mut acc = self.compile_node(last, next)?;
                for br in iter {
                    let left = self.compile_node(br, next)?;
                    acc = self.push(NfaState::Split(left, acc))?;
                }
                Ok(acc)
            }
            RegexAst::Repeat { node, min, max } => {
                let tail = match max {
                    None => {
                        let split_id = self.push(NfaState::Jump(next))?;
                        let body = self.compile_node(node, split_id)?;
                        self.states[split_id] = NfaState::Split(body, next);
                        split_id
                    }
                    Some(max_n) => {
                        let mut acc = next;
                        for _ in *min..*max_n {
                            let body = self.compile_node(node, acc)?;
                            acc = self.push(NfaState::Split(body, acc))?;
                        }
                        acc
                    }
                };
                let mut entry = tail;
                for _ in 0..*min {
                    entry = self.compile_node(node, entry)?;
                }
                Ok(entry)
            }
        }
    }
}

/// Sorts [`FeedItem`]s deterministically by timestamp (`newest_first` or chronological oldest-first).
pub fn sort_feed_items_chronologically(items: &mut [FeedItem], newest_first: bool) {
    items.sort_by(|a, b| {
        let time_ord = if newest_first {
            b.timestamp_unix.cmp(&a.timestamp_unix)
        } else {
            a.timestamp_unix.cmp(&b.timestamp_unix)
        };
        time_ord
            .then_with(|| a.plugin_id.cmp(&b.plugin_id))
            .then_with(|| a.id.cmp(&b.id))
    });
}

#[cfg(test)]
mod filter_syntax_tests {
    use super::*;

    #[test]
    fn feed_filter_rules_text_roundtrips_comments_hashtags_handles_regex_and_disabled_lines() {
        let mut disabled_rule = FeedFilterRule::hide("@bot_account");
        disabled_rule.enabled = false;
        let rules = vec![
            FeedFilterRule::hide("crypto scam"),
            FeedFilterRule::collapse_stub("/spoiler\\s+alert/i"),
            FeedFilterRule::hide("#ad"),
            disabled_rule,
        ];

        let formatted = format_feed_filter_rules_text(&rules);
        assert_eq!(
            formatted,
            "crypto scam; hide\n/spoiler\\s+alert/i; stub\n#ad; hide\n# disabled: @bot_account; hide"
        );

        let with_comments = format!(
            "# Unified feed rules\n\n{formatted}\n  # trailing comment\nbare keyword\n"
        );
        let parsed = parse_feed_filter_rules_text(&with_comments).expect("valid rules");
        assert_eq!(parsed.len(), 5);
        assert_eq!(parsed[0], rules[0]);
        assert_eq!(parsed[1], rules[1]);
        assert_eq!(parsed[2], rules[2]);
        assert_eq!(parsed[3], rules[3]);
        assert_eq!(parsed[4], FeedFilterRule::hide("bare keyword"));

        assert!(parse_feed_filter_rules_text("/[unclosed(/i; stub").is_err());
        assert!(parse_feed_filter_rules_text("/unclosed_slash").is_err());
    }
}

