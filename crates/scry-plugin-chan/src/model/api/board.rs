use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BoardCooldowns {
    #[serde(default)]
    pub threads: u32,
    #[serde(default)]
    pub replies: u32,
    #[serde(default)]
    pub images: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    pub board: String,
    pub title: String,
    #[serde(default)]
    pub ws_board: u8,
    #[serde(default = "default_per_page")]
    pub per_page: u32,
    #[serde(default = "default_pages")]
    pub pages: u32,
    #[serde(default)]
    pub max_filesize: u64,
    #[serde(default)]
    pub max_webm_filesize: Option<u64>,
    #[serde(default)]
    pub max_comment_chars: u32,
    #[serde(default)]
    pub max_webm_duration: Option<u32>,
    #[serde(default)]
    pub bump_limit: u32,
    #[serde(default)]
    pub image_limit: u32,
    #[serde(default)]
    pub cooldowns: Option<BoardCooldowns>,
    #[serde(default)]
    pub meta_description: Option<String>,
    #[serde(default)]
    pub spoilers: Option<u8>,
    #[serde(default)]
    pub custom_spoilers: Option<u8>,
    #[serde(default)]
    pub is_archived: Option<u8>,
    #[serde(default)]
    pub board_flags: Option<HashMap<String, String>>,
    #[serde(default)]
    pub country_flags: Option<u8>,
    #[serde(default)]
    pub user_ids: Option<u8>,
    #[serde(default)]
    pub oekaki: Option<u8>,
    #[serde(default)]
    pub sjis_tags: Option<u8>,
    #[serde(default)]
    pub code_tags: Option<u8>,
    #[serde(default)]
    pub math_tags: Option<u8>,
    #[serde(default)]
    pub text_only: Option<u8>,
    #[serde(default)]
    pub forced_anon: Option<u8>,
    #[serde(default)]
    pub webm_audio: Option<u8>,
    #[serde(default)]
    pub require_subject: Option<u8>,
    #[serde(default)]
    pub min_image_width: Option<u32>,
    #[serde(default)]
    pub min_image_height: Option<u32>,
}

fn default_per_page() -> u32 {
    15
}

fn default_pages() -> u32 {
    10
}

impl Board {
    /// True if board is designated work-safe (ws_board == 1).
    pub fn is_work_safe(&self) -> bool {
        self.ws_board == 1
    }

    /// True if board allows spoilers.
    pub fn has_spoilers(&self) -> bool {
        self.spoilers.unwrap_or(0) == 1
    }

    /// True if board maintains an archive of closed threads.
    pub fn has_archive(&self) -> bool {
        self.is_archived.unwrap_or(0) == 1
    }

    /// Display string e.g. "/g/ - Technology"
    pub fn display_name(&self) -> String {
        format!("/{}/ - {}", self.board, self.title)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardsResponse {
    pub boards: Vec<Board>,
    #[serde(default)]
    pub troll_flags: Option<HashMap<String, String>>,
}

impl BoardsResponse {
    pub fn find_board(&self, board_code: &str) -> Option<&Board> {
        let clean = board_code.trim_matches('/').to_lowercase();
        self.boards.iter().find(|b| b.board.eq_ignore_ascii_case(&clean))
    }
}
