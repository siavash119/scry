//! Shared `0600` atomic file persistence and magic-byte / digest media verification for scry.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest, Sha256};

static ATOMIC_WRITE_SEQ: AtomicU64 = AtomicU64::new(1);

/// Sniffed binary or vector media format recognized by scry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SniffedMediaFormat {
    Jpeg,
    Png,
    Gif,
    Webp,
    Bmp,
    Mp4,
    Webm,
    Ogg,
    Svg,
}

impl SniffedMediaFormat {
    pub const fn dot_extension(self) -> &'static str {
        match self {
            Self::Jpeg => ".jpg",
            Self::Png => ".png",
            Self::Gif => ".gif",
            Self::Webp => ".webp",
            Self::Bmp => ".bmp",
            Self::Mp4 => ".mp4",
            Self::Webm => ".webm",
            Self::Ogg => ".ogg",
            Self::Svg => ".svg",
        }
    }

    pub const fn bare_extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Gif => "gif",
            Self::Webp => "webp",
            Self::Bmp => "bmp",
            Self::Mp4 => "mp4",
            Self::Webm => "webm",
            Self::Ogg => "ogg",
            Self::Svg => "svg",
        }
    }

    pub const fn is_raster_or_vector_image(self) -> bool {
        matches!(
            self,
            Self::Jpeg | Self::Png | Self::Gif | Self::Webp | Self::Bmp | Self::Svg
        )
    }
}

/// Optional cryptographic content digest expected for a downloaded media payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExpectedMediaDigest {
    /// Expected 16-byte MD5 digest encoded as 24-char base64 (e.g. `4chan` / FoolFuuka `md5`) or 32-char hex.
    Md5(String),
    /// Expected 32-byte SHA-256 digest encoded as 64-char hex (e.g. `8chan.moe` LynxChan) or base64.
    Sha256(String),
}

const MD5_SHIFTS: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9,
    14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15,
    21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

const MD5_K: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
    0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
    0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
    0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
    0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
    0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
    0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
    0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
];

fn md5_compress_block(state: &mut [u32; 4], block: &[u8; 64]) {
    let mut m = [0u32; 16];
    for (idx, word) in m.iter_mut().enumerate() {
        let off = idx * 4;
        *word = u32::from_le_bytes([block[off], block[off + 1], block[off + 2], block[off + 3]]);
    }

    let mut a = state[0];
    let mut b = state[1];
    let mut c = state[2];
    let mut d = state[3];

    for i in 0..64 {
        let (f, g) = if i < 16 {
            ((b & c) | (!b & d), i)
        } else if i < 32 {
            ((d & b) | (!d & c), (5 * i + 1) % 16)
        } else if i < 48 {
            (b ^ c ^ d, (3 * i + 5) % 16)
        } else {
            (c ^ (b | !d), (7 * i) % 16)
        };
        let sum = a
            .wrapping_add(f)
            .wrapping_add(MD5_K[i])
            .wrapping_add(m[g]);
        a = d;
        d = c;
        c = b;
        b = b.wrapping_add(sum.rotate_left(MD5_SHIFTS[i]));
    }

    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
}

/// Computes the RFC 1321 16-byte MD5 digest of `bytes`.
pub fn md5_bytes(bytes: &[u8]) -> [u8; 16] {
    let mut state = [0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32];
    let (blocks, rem) = bytes.as_chunks::<64>();
    for block in blocks {
        md5_compress_block(&mut state, block);
    }
    let mut tail = [0u8; 128];
    tail[..rem.len()].copy_from_slice(rem);
    tail[rem.len()] = 0x80;

    let bit_len = (bytes.len() as u64).wrapping_mul(8);
    let total_tail_len = if rem.len() < 56 { 64 } else { 128 };
    tail[total_tail_len - 8..total_tail_len].copy_from_slice(&bit_len.to_le_bytes());

    let mut first = [0u8; 64];
    first.copy_from_slice(&tail[..64]);
    md5_compress_block(&mut state, &first);
    if total_tail_len == 128 {
        let mut second = [0u8; 64];
        second.copy_from_slice(&tail[64..128]);
        md5_compress_block(&mut state, &second);
    }

    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&state[0].to_le_bytes());
    out[4..8].copy_from_slice(&state[1].to_le_bytes());
    out[8..12].copy_from_slice(&state[2].to_le_bytes());
    out[12..16].copy_from_slice(&state[3].to_le_bytes());
    out
}

fn encode_lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn encode_standard_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let mut i = 0;
    while i + 3 <= bytes.len() {
        let n = (u32::from(bytes[i]) << 16)
            | (u32::from(bytes[i + 1]) << 8)
            | u32::from(bytes[i + 2]);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push(TABLE[(n & 0x3f) as usize] as char);
        i += 3;
    }
    let rem = bytes.len() - i;
    if rem == 1 {
        let n = u32::from(bytes[i]) << 16;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let n = (u32::from(bytes[i]) << 16) | (u32::from(bytes[i + 1]) << 8);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push('=');
    }
    out
}

fn decode_hex_exact<const N: usize>(raw: &str) -> Option<[u8; N]> {
    let trimmed = raw.trim();
    if trimmed.len() != N * 2 {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let mut out = [0u8; N];
    for (idx, slot) in out.iter_mut().enumerate() {
        let hi = (bytes[idx * 2] as char).to_digit(16)?;
        let lo = (bytes[idx * 2 + 1] as char).to_digit(16)?;
        *slot = ((hi << 4) | lo) as u8;
    }
    Some(out)
}

fn decode_b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

fn decode_base64_exact<const N: usize>(raw: &str) -> Option<[u8; N]> {
    let stripped: Vec<u8> = raw
        .trim()
        .bytes()
        .filter(|&b| b != b'=')
        .collect();
    if stripped.is_empty() || stripped.len() % 4 == 1 {
        return None;
    }
    let mut decoded = Vec::with_capacity((stripped.len() * 3) / 4 + 3);
    let mut i = 0;
    while i + 4 <= stripped.len() {
        let a = u32::from(decode_b64_val(stripped[i])?);
        let b = u32::from(decode_b64_val(stripped[i + 1])?);
        let c = u32::from(decode_b64_val(stripped[i + 2])?);
        let d = u32::from(decode_b64_val(stripped[i + 3])?);
        let n = (a << 18) | (b << 12) | (c << 6) | d;
        decoded.push(((n >> 16) & 0xff) as u8);
        decoded.push(((n >> 8) & 0xff) as u8);
        decoded.push((n & 0xff) as u8);
        i += 4;
    }
    let rem = stripped.len() - i;
    if rem == 2 {
        let a = u32::from(decode_b64_val(stripped[i])?);
        let b = u32::from(decode_b64_val(stripped[i + 1])?);
        let n = (a << 18) | (b << 12);
        decoded.push(((n >> 16) & 0xff) as u8);
    } else if rem == 3 {
        let a = u32::from(decode_b64_val(stripped[i])?);
        let b = u32::from(decode_b64_val(stripped[i + 1])?);
        let c = u32::from(decode_b64_val(stripped[i + 2])?);
        let n = (a << 18) | (b << 12) | (c << 6);
        decoded.push(((n >> 16) & 0xff) as u8);
        decoded.push(((n >> 8) & 0xff) as u8);
    }
    if decoded.len() != N {
        return None;
    }
    let mut out = [0u8; N];
    out.copy_from_slice(&decoded);
    Some(out)
}

/// Computes the lowercase 32-character hex MD5 digest of `bytes`.
pub fn md5_hex(bytes: &[u8]) -> String {
    encode_lower_hex(&md5_bytes(bytes))
}

/// Computes the standard 24-character Base64 MD5 digest of `bytes` (matching `4chan` wire `md5`).
pub fn md5_base64(bytes: &[u8]) -> String {
    encode_standard_base64(&md5_bytes(bytes))
}

/// Computes the 32-byte SHA-256 digest of `bytes`.
pub fn sha256_bytes(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

/// Computes the lowercase 64-character hex SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    encode_lower_hex(&sha256_bytes(bytes))
}

/// Atomically writes `bytes` to `path` via an owner-only (`0600` on Unix) temporary sibling file,
/// flushing and syncing before atomic `rename`, and removing any temporary file on failure.
pub fn write_atomic_0600(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
    }

    let seq = ATOMIC_WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("asset.bin");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{pid}.{seq}"));

    let write_res = (|| -> Result<(), String> {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts
            .open(&tmp_path)
            .map_err(|e| format!("Failed to open temp file {}: {e}", tmp_path.display()))?;
        file.write_all(bytes)
            .map_err(|e| format!("Failed to write temp file {}: {e}", tmp_path.display()))?;
        file.flush()
            .map_err(|e| format!("Failed to flush temp file {}: {e}", tmp_path.display()))?;
        let _ = file.sync_all();
        drop(file);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600));
        }

        let written_len = std::fs::metadata(&tmp_path)
            .map(|m| m.len())
            .map_err(|e| format!("Failed to stat temp file {}: {e}", tmp_path.display()))?;
        if written_len != bytes.len() as u64 {
            return Err(format!(
                "Atomic write size mismatch for {} (expected {}, got {})",
                path.display(),
                bytes.len(),
                written_len
            ));
        }

        std::fs::rename(&tmp_path, path).map_err(|e| {
            format!(
                "Failed to atomically rename {} to {}: {e}",
                tmp_path.display(),
                path.display()
            )
        })
    })();

    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    }
    write_res
}

/// Returns `true` if `bytes` begins with an HTML page, anti-bot/Cloudflare challenge page, or JSON
/// error document masquerading as binary media.
pub fn is_challenge_or_error_payload(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(1024)];
    let stripped = head
        .strip_prefix(&[0xEF, 0xBB, 0xBF])
        .unwrap_or(head);
    let trimmed: &[u8] = match stripped.iter().position(|b| !b.is_ascii_whitespace()) {
        Some(idx) => &stripped[idx..],
        None => return false,
    };
    let lower_head = String::from_utf8_lossy(trimmed).to_ascii_lowercase();
    if lower_head.starts_with("<!doctype")
        || lower_head.starts_with("<html")
        || lower_head.starts_with("<head")
        || lower_head.starts_with("<body")
        || lower_head.starts_with("<script")
        || lower_head.starts_with("<title")
        || lower_head.contains("cf_chl_opt")
        || lower_head.contains("cf-browser-verification")
        || lower_head.contains("challenges.cloudflare.com")
        || lower_head.contains("attention required! | cloudflare")
        || (lower_head.contains("<title>just a moment") && lower_head.contains("cloudflare"))
    {
        return true;
    }
    if (lower_head.starts_with('{') || lower_head.starts_with('['))
        && (lower_head.contains("\"errors\"")
            || lower_head.contains("\"error\"")
            || lower_head.contains("\"status\":\"error\""))
    {
        return true;
    }
    false
}

fn is_svg_bytes(bytes: &[u8]) -> bool {
    if is_challenge_or_error_payload(bytes) {
        return false;
    }
    let head = &bytes[..bytes.len().min(512)];
    let head_str = String::from_utf8_lossy(head);
    let t = head_str.trim_start_matches('\u{feff}').trim_start();
    let lower = t.to_ascii_lowercase();
    lower.starts_with("<svg") || (lower.starts_with("<?xml") && lower.contains("<svg"))
}

/// Sniffs [`SniffedMediaFormat`] from binary/vector magic bytes, returning `None` on empty,
/// unrecognized, or HTML/JSON challenge payloads.
pub fn sniff_media_format(bytes: &[u8]) -> Option<SniffedMediaFormat> {
    if bytes.is_empty() {
        return None;
    }
    if bytes.starts_with(b"\xFF\xD8\xFF") {
        Some(SniffedMediaFormat::Jpeg)
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(SniffedMediaFormat::Png)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(SniffedMediaFormat::Gif)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(SniffedMediaFormat::Webp)
    } else if bytes.len() >= 14 && bytes.starts_with(b"BM") {
        Some(SniffedMediaFormat::Bmp)
    } else if bytes.len() >= 8
        && matches!(
            &bytes[4..8],
            b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free"
        )
    {
        Some(SniffedMediaFormat::Mp4)
    } else if bytes.starts_with(b"\x1A\x45\xDF\xA3") {
        Some(SniffedMediaFormat::Webm)
    } else if bytes.starts_with(b"OggS") {
        Some(SniffedMediaFormat::Ogg)
    } else if is_svg_bytes(bytes) {
        Some(SniffedMediaFormat::Svg)
    } else {
        None
    }
}

/// Sniffs the canonical leading-dot file extension (`.jpg`, `.png`, `.gif`, `.webp`, `.bmp`,
/// `.mp4`, `.webm`, `.ogg`, `.svg`) from `bytes`.
pub fn sniff_media_extension(bytes: &[u8]) -> Option<&'static str> {
    sniff_media_format(bytes).map(SniffedMediaFormat::dot_extension)
}

/// Returns `true` if `path` exists on disk, is non-empty, and begins with recognized media magic bytes.
pub fn check_magic_bytes_on_disk(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(meta) = file.metadata() else {
        return false;
    };
    if meta.len() == 0 {
        return false;
    }
    let mut buf = [0u8; 512];
    let n = file.read(&mut buf).unwrap_or(0);
    sniff_media_format(&buf[..n]).is_some()
}

/// Verifies `bytes` against an [`ExpectedMediaDigest`] (accepting hex or Base64 encodings).
pub fn verify_digest(bytes: &[u8], expected: &ExpectedMediaDigest) -> Result<(), String> {
    match expected {
        ExpectedMediaDigest::Md5(raw) => {
            let expected_bytes = decode_hex_exact::<16>(raw)
                .or_else(|| decode_base64_exact::<16>(raw))
                .ok_or_else(|| format!("Invalid expected MD5 digest format: '{raw}'"))?;
            let actual_bytes = md5_bytes(bytes);
            if actual_bytes != expected_bytes {
                return Err(format!(
                    "MD5 digest mismatch (expected {}, got {})",
                    encode_lower_hex(&expected_bytes),
                    encode_lower_hex(&actual_bytes)
                ));
            }
            Ok(())
        }
        ExpectedMediaDigest::Sha256(raw) => {
            let expected_bytes = decode_hex_exact::<32>(raw)
                .or_else(|| decode_base64_exact::<32>(raw))
                .ok_or_else(|| format!("Invalid expected SHA-256 digest format: '{raw}'"))?;
            let actual_bytes = sha256_bytes(bytes);
            if actual_bytes != expected_bytes {
                return Err(format!(
                    "SHA-256 digest mismatch (expected {}, got {})",
                    encode_lower_hex(&expected_bytes),
                    encode_lower_hex(&actual_bytes)
                ));
            }
            Ok(())
        }
    }
}

/// Verifies that `bytes` is a non-empty, non-challenge media payload with recognized magic bytes
/// and (when supplied) a matching MD5 or SHA-256 cryptographic digest.
pub fn verify_media_payload(
    bytes: &[u8],
    expected_digest: Option<&ExpectedMediaDigest>,
) -> Result<SniffedMediaFormat, String> {
    if bytes.is_empty() {
        return Err("Empty media payload".to_string());
    }
    if is_challenge_or_error_payload(bytes) {
        return Err("HTML or JSON challenge/error body masquerading as media".to_string());
    }
    let fmt = sniff_media_format(bytes)
        .ok_or_else(|| "Unrecognized or corrupted media magic bytes".to_string())?;
    if let Some(expected) = expected_digest {
        verify_digest(bytes, expected)?;
    }
    Ok(fmt)
}

fn is_valid_utf8_prefix(bytes: &[u8]) -> bool {
    let mut end = bytes.len().min(512);
    while end > 0 && (bytes[end - 1] & 0b1100_0000) == 0b1000_0000 {
        end -= 1;
    }
    if end > 0 && bytes[end - 1] >= 0x80 && std::str::from_utf8(&bytes[..end]).is_err() {
        end -= 1;
    }
    end > 0 && std::str::from_utf8(&bytes[..end]).is_ok()
}

/// Verifies an attachment payload against its optional declared extension (supporting `.txt` plain
/// UTF-8 attachments while rejecting HTML challenge bodies) and optional MD5 / SHA-256 digest.
pub fn verify_attachment_payload(
    bytes: &[u8],
    declared_ext: Option<&str>,
    expected_digest: Option<&ExpectedMediaDigest>,
) -> Result<Option<SniffedMediaFormat>, String> {
    if bytes.is_empty() {
        return Err("Empty attachment payload".to_string());
    }
    if is_challenge_or_error_payload(bytes) {
        return Err("HTML or JSON challenge/error body masquerading as attachment".to_string());
    }
    if declared_ext
        .map(|e| e.trim().trim_start_matches('.'))
        .is_some_and(|e| e.eq_ignore_ascii_case("txt"))
    {
        if bytes.starts_with(b"Mock ") {
            return Err("Placeholder text attachment rejected".to_string());
        }
        if !is_valid_utf8_prefix(bytes) {
            return Err("Invalid UTF-8 in .txt attachment".to_string());
        }
        if let Some(expected) = expected_digest {
            verify_digest(bytes, expected)?;
        }
        return Ok(None);
    }
    verify_media_payload(bytes, expected_digest).map(Some)
}

/// Sniffs recognized standalone audio container/stream magic bytes, returning a bare lowercase
/// extension (`"mp3"`, `"ogg"`, `"flac"`, `"wav"`, `"m4a"`, `"webm"`).
pub fn sniff_audio_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < 4 {
        return None;
    }
    // ID3v2-tagged MP3
    if bytes.starts_with(b"ID3") {
        return Some("mp3");
    }
    // Raw MPEG-1/2/2.5 Layer III frame sync (0xFF followed by 0xE0..=0xFF with valid layer bits)
    if bytes[0] == 0xFF
        && (bytes[1] & 0xE0) == 0xE0
        && (bytes[1] & 0x06) != 0x00
        && (bytes[1] & 0x18) != 0x08
    {
        return Some("mp3");
    }
    // Ogg / Opus / Vorbis
    if bytes.starts_with(b"OggS") {
        return Some("ogg");
    }
    // FLAC
    if bytes.starts_with(b"fLaC") {
        return Some("flac");
    }
    // RIFF WAVE
    if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WAVE" {
        return Some("wav");
    }
    // ISO Base Media (M4A / MP4 audio)
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        return Some("m4a");
    }
    // EBML / WebM / Matroska audio
    if bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return Some("webm");
    }
    None
}

/// Verifies that `bytes` is a non-empty, non-HTML/JSON audio payload with recognized audio magic
/// bytes (`MP3`, `OGG/Opus`, `FLAC`, `WAV`, `M4A/MP4`, or `WebM`), returning its canonical bare
/// file extension.
pub fn verify_audio_payload(bytes: &[u8]) -> Result<&'static str, String> {
    if bytes.is_empty() {
        return Err("Empty audio payload".to_string());
    }
    if is_challenge_or_error_payload(bytes) {
        return Err("HTML or JSON response masquerading as audio".to_string());
    }
    sniff_audio_extension(bytes)
        .ok_or_else(|| "Unrecognized or unsupported companion audio format".to_string())
}

/// Exclusively creates a newly randomized `0700` directory under `base` using atomic
/// `DirBuilder::create` (`O_EXCL`-equivalent) with retry on collision, preventing pre-created
/// symlink or race attacks in shared temporary directories.
pub(crate) fn create_exclusive_random_dir_0700(
    base: &Path,
    prefix: &str,
    seq_counter: &AtomicU64,
) -> Result<std::path::PathBuf, String> {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};

    if !base.exists() {
        std::fs::create_dir_all(base)
            .map_err(|e| format!("Failed to create base directory {}: {e}", base.display()))?;
    }
    let pid = std::process::id();
    const MAX_ATTEMPTS: usize = 8;
    for attempt in 0..MAX_ATTEMPTS {
        let seq = seq_counter.fetch_add(1, Ordering::Relaxed);
        let mut h1 = RandomState::new().build_hasher();
        h1.write_u64(seq);
        h1.write_u32(pid);
        let mut h2 = RandomState::new().build_hasher();
        h2.write_usize(attempt);
        h2.write_u64(h1.finish());
        let suffix = format!("{:016x}{:016x}", h1.finish(), h2.finish());
        let dir = base.join(format!("{prefix}-{pid}-{suffix}"));

        let create_res = {
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                std::fs::DirBuilder::new().mode(0o700).create(&dir)
            }
            #[cfg(not(unix))]
            {
                std::fs::DirBuilder::new().create(&dir)
            }
        };
        match create_res {
            Ok(()) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if let Err(e) =
                        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
                    {
                        let _ = std::fs::remove_dir_all(&dir);
                        return Err(format!(
                            "Failed to set 0700 permissions on restricted directory {}: {e}",
                            dir.display()
                        ));
                    }
                }
                return Ok(dir);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(format!(
                    "Failed to create restricted directory {}: {e}",
                    dir.display()
                ));
            }
        }
    }
    Err(format!(
        "Failed to create unique restricted directory under {} after {MAX_ATTEMPTS} attempts",
        base.display()
    ))
}
