use dioxus::prelude::*;
use crate::components::content::ContentArea;
use crate::components::modal::{ModalManager, ModalType};
use crate::components::navbar::Navbar;
use crate::components::sidebar::Sidebar;
use crate::model::settings::AppSettings;
use crate::model::tab::{TabId, TabKind, TabTree};

const APP_STYLE: &str = r#"
:root {
    --bg-base: #101216;
    --bg-surface: #171922;
    --bg-card: #1f222e;
    --bg-card-hover: #272a39;
    --bg-input: #13141c;
    --border-color: #2b2f40;
    --border-subtle: #212534;
    --accent: #4c72d6;
    --accent-hover: #5d83e7;
    --accent-green: #5ea832;
    --accent-orange: #df7b28;
    --danger: #cf4343;
    --danger-hover: #e05353;
    --text-primary: #f0f2f5;
    --text-secondary: #9aa1b5;
    --text-muted: #676d82;
    --font-sans: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif;
    --font-mono: "JetBrains Mono", Consolas, "Liberation Mono", Menlo, Courier, monospace;
}

* {
    box-sizing: border-box;
    margin: 0;
    padding: 0;
}

body, html {
    width: 100%;
    height: 100%;
    background-color: var(--bg-base);
    color: var(--text-primary);
    font-family: var(--font-sans);
    font-size: 13px;
    line-height: 1.4;
    overflow: hidden;
    user-select: none;
}

.app-root {
    display: flex;
    flex-direction: column;
    width: 100vw;
    height: 100vh;
    outline: none;
}

/* TOP NAVBAR */
.navbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 48px;
    background: var(--bg-surface);
    border-bottom: 1px solid var(--border-color);
    padding: 0 12px;
    gap: 12px;
    flex-shrink: 0;
    z-index: 10;
}

.navbar-left {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 280px;
}

.navbar-history-group {
    display: flex;
    align-items: center;
    gap: 2px;
    background: var(--bg-base);
    border: 1px solid var(--border-subtle);
    border-radius: 6px;
    padding: 2px;
}

.navbar-breadcrumbs {
    display: flex;
    align-items: center;
    gap: 4px;
    margin-left: 6px;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
}

.crumb-separator {
    color: var(--text-muted);
    font-size: 12px;
}

.crumb-item {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    background: transparent;
    border: none;
    color: var(--text-secondary);
    font-size: 12px;
    cursor: pointer;
    padding: 2px 6px;
    border-radius: 4px;
    max-width: 180px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
}

.crumb-item:hover {
    color: var(--text-primary);
    background: var(--bg-card);
}

.crumb-icon {
    font-size: 12px;
}

.navbar-center {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: 1;
    max-width: 650px;
}

.address-bar-container {
    display: flex;
    align-items: center;
    flex: 1;
    background: var(--bg-input);
    border: 1px solid var(--border-color);
    border-radius: 6px;
    padding: 2px 6px;
    transition: border-color 0.15s ease;
}

.address-bar-container:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
}

.address-protocol {
    color: var(--text-muted);
    font-family: var(--font-mono);
    font-size: 11px;
    padding-right: 4px;
}

.address-input {
    flex: 1;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: 12px;
    padding: 4px 6px;
}

.address-submit-btn {
    background: var(--bg-card);
    border: 1px solid var(--border-color);
    border-radius: 4px;
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 600;
    padding: 2px 8px;
    cursor: pointer;
}

.address-submit-btn:hover {
    background: var(--accent);
    border-color: var(--accent);
}

.quick-board-pills {
    display: flex;
    align-items: center;
    gap: 4px;
}

.board-pill {
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: 4px;
    color: var(--text-secondary);
    font-family: var(--font-mono);
    font-size: 11px;
    padding: 3px 6px;
    cursor: pointer;
    transition: all 0.1s ease;
}

.board-pill:hover {
    background: var(--accent);
    color: #fff;
    border-color: var(--accent);
}

.navbar-right {
    display: flex;
    align-items: center;
    gap: 8px;
}

/* MAIN LAYOUT WITH TREE STYLE TABS SIDEBAR */
.main-wrapper {
    display: flex;
    flex: 1;
    height: calc(100vh - 48px);
    overflow: hidden;
}

/* SIDEBAR */
.sidebar {
    width: 290px;
    min-width: 220px;
    max-width: 420px;
    background: var(--bg-surface);
    border-right: 1px solid var(--border-color);
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    user-select: none;
}

.sidebar-header {
    padding: 10px 12px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 8px;
}

.sidebar-brand {
    display: flex;
    align-items: center;
    gap: 6px;
}

.brand-logo {
    font-size: 18px;
}

.brand-name {
    font-size: 15px;
    font-weight: 700;
    color: var(--text-primary);
    letter-spacing: 0.5px;
}

.badge-version {
    font-size: 10px;
    color: var(--accent-green);
    background: rgba(94, 168, 50, 0.15);
    padding: 1px 5px;
    border-radius: 4px;
    margin-left: auto;
    font-family: var(--font-mono);
}

.sidebar-actions {
    display: flex;
    gap: 6px;
}

.sidebar-tree-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border-subtle);
    background: rgba(0, 0, 0, 0.15);
}

.tree-header-title {
    font-size: 10px;
    font-weight: 700;
    color: var(--text-muted);
    letter-spacing: 0.8px;
}

.tree-header-stats {
    font-size: 11px;
    color: var(--text-muted);
    font-family: var(--font-mono);
}

.sidebar-tabs-list {
    flex: 1;
    overflow-y: auto;
    overflow-x: hidden;
    padding: 6px 0;
}

.sidebar-empty-state {
    padding: 24px 16px;
    text-align: center;
    color: var(--text-muted);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
}

/* TAB ROW (TREE ITEM) */
.tab-row {
    display: flex;
    align-items: center;
    height: 32px;
    padding-right: 8px;
    margin: 1px 4px;
    border-radius: 5px;
    cursor: pointer;
    position: relative;
    color: var(--text-secondary);
    transition: background 0.1s ease, color 0.1s ease;
}

.tab-row:hover {
    background: var(--bg-card);
    color: var(--text-primary);
}

.tab-row.active {
    background: #23283a;
    color: #fff;
    font-weight: 600;
    box-shadow: inset 2px 0 0 var(--accent);
}

.tab-row.is-container {
    font-weight: 600;
}

.tree-guide-indent {
    width: 6px;
    height: 100%;
    border-left: 1px dashed var(--border-color);
    margin-right: 4px;
    flex-shrink: 0;
}

.chevron-toggle {
    background: transparent;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    width: 18px;
    height: 18px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: 3px;
    font-size: 11px;
    flex-shrink: 0;
}

.chevron-toggle:hover {
    color: var(--text-primary);
    background: var(--bg-card-hover);
}

.chevron-placeholder {
    width: 18px;
    flex-shrink: 0;
}

.tab-icon {
    font-size: 13px;
    margin-right: 6px;
    flex-shrink: 0;
}

.tab-title-container {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    margin-right: 4px;
}

.tab-title {
    font-size: 12px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    display: block;
}

.tab-rename-input {
    background: var(--bg-input);
    border: 1px solid var(--accent);
    color: var(--text-primary);
    font-size: 12px;
    padding: 1px 4px;
    border-radius: 3px;
    width: 100%;
    outline: none;
}

.badge {
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 10px;
    font-family: var(--font-mono);
    margin-right: 4px;
    flex-shrink: 0;
}

.badge-empty {
    background: rgba(223, 123, 40, 0.18);
    color: var(--accent-orange);
    border: 1px solid rgba(223, 123, 40, 0.3);
}

.badge-count {
    background: var(--bg-card);
    color: var(--text-muted);
    border: 1px solid var(--border-subtle);
}

.badge-primary {
    background: rgba(76, 114, 214, 0.2);
    color: #89a8ff;
    border: 1px solid rgba(76, 114, 214, 0.4);
}

.badge-warning {
    background: rgba(223, 123, 40, 0.2);
    color: #ffa352;
    border: 1px solid rgba(223, 123, 40, 0.4);
}

.badge-info {
    background: rgba(94, 168, 50, 0.2);
    color: #8edc5d;
    border: 1px solid rgba(94, 168, 50, 0.4);
}

.badge-neutral {
    background: var(--bg-card);
    color: var(--text-muted);
    border: 1px solid var(--border-color);
}

.tab-actions-hover {
    display: none;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
}

.tab-row:hover .tab-actions-hover {
    display: flex;
}

/* Drag and Drop & Indentation */
.tab-row.is-dragging {
    opacity: 0.4;
    border: 1px dashed var(--accent);
    cursor: grabbing;
}

.tab-row.is-drag-root {
    opacity: 0.55;
    border: 1px dashed var(--accent);
    box-shadow: 0 0 10px rgba(76, 114, 214, 0.5);
    cursor: grabbing;
}

.tab-row.is-drag-child {
    opacity: 0.32;
    border-left: 2px dashed var(--accent) !important;
    background: rgba(76, 114, 214, 0.05);
    cursor: grabbing;
}

.badge-moving-subtree {
    background: var(--accent);
    color: #fff;
    font-size: 10px;
    font-weight: 700;
    padding: 1px 6px;
    border-radius: 4px;
    margin-right: 4px;
    box-shadow: 0 0 6px rgba(76, 114, 214, 0.6);
}

.tab-row.drop-target-into {
    background: rgba(76, 114, 214, 0.28) !important;
    box-shadow: inset 0 0 0 2px var(--accent);
    color: #fff;
}

.drop-line {
    position: absolute;
    left: 4px;
    right: 4px;
    height: 3px;
    background: #5d83e7;
    z-index: 100;
    pointer-events: none;
    border-radius: 2px;
    box-shadow: 0 0 6px rgba(93, 131, 231, 0.9);
}

.drop-line-before {
    top: -2px;
}

.drop-line-after {
    bottom: -2px;
}

.drop-line-circle {
    position: absolute;
    left: -4px;
    top: -3.5px;
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: #5d83e7;
    box-shadow: 0 0 6px rgba(93, 131, 231, 0.9);
}

.badge-drop-into {
    background: var(--accent);
    color: #fff;
    font-size: 10px;
    font-weight: 700;
    padding: 1px 5px;
    border-radius: 4px;
    margin-right: 4px;
}

.drag-handle {
    font-size: 11px;
    color: var(--text-muted);
    cursor: grab;
    margin-right: 4px;
    opacity: 0.35;
    transition: opacity 0.15s ease;
}

.tab-row:hover .drag-handle {
    opacity: 0.85;
}

.sidebar-drop-bottom {
    margin: 8px 10px;
    padding: 8px;
    border: 1px dashed var(--border-color);
    border-radius: 6px;
    text-align: center;
    color: var(--text-muted);
    font-size: 11px;
    transition: all 0.15s ease;
}

.sidebar-drop-bottom:hover {
    border-color: var(--accent);
    color: var(--accent);
    background: rgba(76, 114, 214, 0.1);
}

/* BOARD INDEX & THREAD VIEW STYLES (Milestone 3) */
.board-view-container {
    width: 100%;
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 16px;
    outline: none;
    box-sizing: border-box;
}

.board-toolbar {
    background: var(--bg-surface);
    border: 1px solid var(--border-color);
    border-radius: 8px;
    padding: 10px 16px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
}

.toolbar-left {
    display: flex;
    align-items: center;
    gap: 8px;
}

.board-title {
    font-size: 18px;
    font-weight: 700;
    color: var(--text-primary);
}

.board-page-pill {
    background: rgba(76, 114, 214, 0.2);
    color: #89a8ff;
    border: 1px solid rgba(76, 114, 214, 0.4);
    font-size: 11px;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 4px;
}

.toolbar-center {
    flex: 1;
    max-width: 380px;
}

.board-search-box {
    display: flex;
    align-items: center;
    background: var(--bg-input);
    border: 1px solid var(--border-color);
    border-radius: 6px;
    padding: 2px 8px;
    gap: 6px;
}

.board-search-box:focus-within {
    border-color: var(--accent);
}

.search-icon {
    font-size: 12px;
    color: var(--text-muted);
}

.board-search-input {
    flex: 1;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 12px;
    padding: 3px 0;
}

.search-clear-btn {
    background: transparent;
    border: none;
    color: var(--text-muted);
    font-size: 14px;
    cursor: pointer;
}

.toolbar-right {
    display: flex;
    align-items: center;
    gap: 6px;
}

.pagination-bar {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 4px 0;
}

.pagination-label {
    font-size: 12px;
    color: var(--text-muted);
    font-weight: 600;
    margin-right: 4px;
}

.pagination-btn {
    background: var(--bg-surface);
    border: 1px solid var(--border-color);
    color: var(--text-secondary);
    padding: 3px 8px;
    border-radius: 4px;
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
    transition: all 0.1s ease;
}

.pagination-btn:hover {
    background: var(--bg-card);
    color: var(--text-primary);
    border-color: var(--text-muted);
}

.pagination-btn.active {
    background: var(--accent);
    color: #fff;
    border-color: var(--accent);
}

.threads-stream {
    display: flex;
    flex-direction: column;
    gap: 16px;
    width: 100%;
}

.thread-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-color);
    border-radius: 8px;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    transition: border-color 0.15s ease, box-shadow 0.15s ease;
    width: 100%;
    box-sizing: border-box;
}

.thread-card:hover {
    border-color: #3f455d;
}

.thread-card.is-focused {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
}

.thread-op-wrapper {
    display: flex;
    gap: 18px;
    align-items: flex-start;
    width: 100%;
}

.post-file-box {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-width: 260px;
    flex-shrink: 0;
}

.file-meta-line {
    display: flex;
    flex-direction: column;
    font-size: 11px;
    line-height: 1.2;
}

.file-name-label {
    color: var(--accent-hover);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
    cursor: pointer;
}

.file-name-label:hover {
    text-decoration: underline;
}

.file-dimensions {
    color: var(--text-muted);
    font-size: 10px;
    font-family: var(--font-mono);
}

.file-thumb-container {
    position: relative;
    border-radius: 6px;
    overflow: hidden;
    cursor: pointer;
    background: var(--bg-base);
    border: 1px solid var(--border-color);
    display: inline-block;
}

.file-thumb-container:hover .file-thumbnail {
    opacity: 0.9;
    transform: scale(1.02);
}

.file-thumbnail {
    display: block;
    max-width: 250px;
    max-height: 200px;
    object-fit: cover;
    transition: transform 0.15s ease, opacity 0.15s ease;
}

.spoiler-tag-overlay {
    position: absolute;
    bottom: 4px;
    left: 4px;
    background: rgba(207, 67, 67, 0.85);
    color: #fff;
    font-size: 9px;
    font-weight: 700;
    padding: 1px 4px;
    border-radius: 3px;
    letter-spacing: 0.5px;
}

.post-main-content {
    display: flex;
    flex-direction: column;
    gap: 8px;
    flex: 1;
    overflow: hidden;
}

.post-header {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 12px;
}

.post-no-badge {
    color: var(--text-muted);
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: 600;
}

.country-flag-icon {
    width: 16px;
    height: 11px;
    display: inline-block;
    vertical-align: middle;
}

.post-author {
    color: #57b665;
    font-weight: 700;
}

.post-tripcode {
    color: #2e8b57;
    font-family: var(--font-mono);
    font-size: 11px;
}

.post-user-id {
    background: var(--bg-card);
    color: #a0a8be;
    font-family: var(--font-mono);
    font-size: 10px;
    padding: 1px 4px;
    border-radius: 3px;
    border: 1px solid var(--border-subtle);
}

.post-date-time {
    color: var(--text-muted);
    font-size: 11px;
}

.thread-subject {
    color: #89a8ff;
    font-size: 16px;
    font-weight: 700;
    line-height: 1.3;
}

.post-comment-body {
    color: var(--text-primary);
    font-size: 13px;
    line-height: 1.5;
    word-break: break-word;
}

.formatted-comment {
    display: flex;
    flex-direction: column;
    gap: 2px;
}

.comment-line {
    margin: 0;
}

.comment-line.greentext {
    color: #789922;
}

.comment-line.quotelink {
    color: #4c72d6;
    font-weight: 600;
}

.thread-card-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-top: 6px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
}

.thread-stats-pill {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--text-muted);
    font-size: 12px;
}

.stat-separator {
    color: var(--border-color);
}

.omitted-posts-banner {
    background: var(--bg-card);
    border: 1px dashed var(--border-color);
    border-radius: 6px;
    padding: 6px 12px;
    font-size: 12px;
    color: var(--text-muted);
    cursor: pointer;
    transition: all 0.15s ease;
}

.omitted-posts-banner:hover {
    color: var(--accent);
    border-color: var(--accent);
}

.thread-teaser-replies {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-left: 18px;
    border-left: 2px solid var(--border-color);
    padding-left: 12px;
    width: calc(100% - 18px);
    box-sizing: border-box;
}

.teaser-reply-card {
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: 6px;
    padding: 8px 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: 100%;
    box-sizing: border-box;
}

.reply-header {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
}

.reply-no {
    color: var(--text-muted);
    font-family: var(--font-mono);
    font-weight: 600;
}

.reply-author {
    color: #57b665;
    font-weight: 700;
}

.reply-time {
    color: var(--text-muted);
}

.reply-body {
    display: flex;
    gap: 10px;
    align-items: flex-start;
}

.reply-file-thumb {
    cursor: pointer;
    flex-shrink: 0;
}

.reply-img {
    max-width: 100px;
    max-height: 80px;
    object-fit: cover;
    border-radius: 4px;
    border: 1px solid var(--border-color);
}

.reply-comment-wrapper {
    flex: 1;
    font-size: 12px;
    line-height: 1.4;
}

.board-empty-results, .board-error-card, .board-loading-state {
    padding: 48px;
    text-align: center;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-color);
    border-radius: 8px;
}

.loading-spinner {
    width: 32px;
    height: 32px;
    border: 3px solid rgba(76, 114, 214, 0.2);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
}

@keyframes spin {
    to { transform: rotate(360deg); }
}

.lightbox-backdrop {
    position: fixed;
    top: 0;
    left: 0;
    width: 100vw;
    height: 100vh;
    background: rgba(0, 0, 0, 0.85);
    backdrop-filter: blur(4px);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 2000;
}

.lightbox-content {
    background: var(--bg-surface);
    border: 1px solid var(--border-color);
    border-radius: 8px;
    max-width: 90vw;
    max-height: 90vh;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    box-shadow: 0 16px 40px rgba(0, 0, 0, 0.7);
}

.lightbox-header {
    padding: 8px 14px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
}

.lightbox-nav-controls {
    display: flex;
    align-items: center;
    gap: 8px;
}

/* THREAD VIEW (Milestone 4 & FEATURES.md 5) */
.thread-view-container {
    width: 100%;
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 16px;
    outline: none;
    box-sizing: border-box;
}

.container-merged-view {
    width: 100%;
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 16px;
    outline: none;
    box-sizing: border-box;
}

.thread-toolbar {
    background: var(--bg-surface);
    border: 1px solid var(--border-color);
    border-radius: 8px;
    padding: 10px 16px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
}

.thread-view-title {
    font-size: 17px;
    font-weight: 700;
    color: var(--text-primary);
}

.view-mode-toggle-group {
    display: flex;
    background: var(--bg-base);
    border: 1px solid var(--border-color);
    border-radius: 6px;
    padding: 2px;
    gap: 2px;
}

.mode-btn {
    background: transparent;
    border: none;
    color: var(--text-secondary);
    padding: 4px 10px;
    border-radius: 4px;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: all 0.15s ease;
}

.mode-btn:hover {
    color: var(--text-primary);
}

.mode-btn.active {
    background: var(--accent);
    color: #fff;
}

.merged-threads-bar {
    background: rgba(76, 114, 214, 0.1);
    border: 1px solid rgba(76, 114, 214, 0.3);
    border-radius: 8px;
    padding: 8px 14px;
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
}

.merged-label {
    font-size: 12px;
    font-weight: 700;
    color: var(--accent);
}

.merged-pill {
    background: var(--bg-surface);
    border: 1px solid var(--border-color);
    border-radius: 4px;
    padding: 2px 8px;
    font-size: 11px;
    font-family: var(--font-mono);
    color: var(--text-primary);
    display: inline-flex;
    align-items: center;
    gap: 6px;
}

.merged-pill.base-thread {
    border-color: var(--accent);
    color: var(--accent);
    font-weight: 600;
}

.merged-remove-btn {
    background: transparent;
    border: none;
    color: var(--text-muted);
    font-size: 13px;
    cursor: pointer;
    padding: 0 2px;
}

.merged-remove-btn:hover {
    color: var(--danger);
}

.merge-input-group {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-left: 6px;
}

.merge-input {
    width: 170px;
    padding: 3px 8px;
    font-size: 12px;
}

.thread-search-bar {
    display: flex;
    align-items: center;
    background: var(--bg-input);
    border: 1px solid var(--border-color);
    border-radius: 6px;
    padding: 3px 10px;
    gap: 8px;
}

.thread-search-bar:focus-within {
    border-color: var(--accent);
}

.thread-search-input {
    flex: 1;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 12px;
    padding: 3px 0;
}

.thread-posts-stream {
    display: flex;
    flex-direction: column;
    gap: 12px;
    width: 100%;
}

.post-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-color);
    border-radius: 8px;
    padding: 14px 18px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    transition: border-color 0.15s ease, box-shadow 0.15s ease;
    content-visibility: auto;
    contain-intrinsic-size: auto 160px;
    width: 100%;
    box-sizing: border-box;
}

.post-card.is-op {
    background: #1b1e2a;
    border-color: #31374a;
}

.post-card.is-reply {
    background: var(--bg-surface);
}

.post-card.is-focused {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px rgba(76, 114, 214, 0.4);
}

.post-card.is-highlighted {
    border-color: #89a8ff !important;
    box-shadow: 0 0 16px rgba(137, 168, 255, 0.6) !important;
    transition: all 0.2s ease;
}

.post-subject-line {
    color: #89a8ff;
    font-size: 15px;
    font-weight: 700;
}

.post-content-layout {
    display: flex;
    gap: 16px;
    align-items: flex-start;
    width: 100%;
}

.post-backlinks-bar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 11px;
    color: var(--text-muted);
    border-top: 1px solid var(--border-subtle);
    padding-top: 6px;
    margin-top: 4px;
    max-width: 100%;
    overflow-wrap: break-word;
    line-height: 1.6;
}

.backlinks-label {
    font-weight: 600;
    white-space: nowrap;
}

.backlink-tag {
    color: var(--accent);
    font-family: var(--font-mono);
    cursor: pointer;
    white-space: nowrap;
    display: inline-block;
}

.backlink-tag:hover {
    text-decoration: underline;
}

/* GALLERY VIEW (FEATURES.md 5.4) */
.gallery-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
    gap: 14px;
}

.gallery-item-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-color);
    border-radius: 8px;
    overflow: hidden;
    cursor: pointer;
    display: flex;
    flex-direction: column;
    transition: all 0.15s ease;
}

.gallery-item-card:hover {
    border-color: var(--accent);
    transform: translateY(-2px);
    box-shadow: 0 6px 16px rgba(0, 0, 0, 0.4);
}

.gallery-thumb-wrapper {
    position: relative;
    background: var(--bg-base);
    height: 160px;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
}

.gallery-thumb-img {
    max-width: 100%;
    max-height: 100%;
    object-fit: cover;
    transition: transform 0.2s ease;
}

.gallery-item-card:hover .gallery-thumb-img {
    transform: scale(1.05);
}

.gallery-meta {
    padding: 8px 10px;
    display: flex;
    flex-direction: column;
    gap: 2px;
    border-top: 1px solid var(--border-subtle);
}

.gallery-filename {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
}

.gallery-dimensions {
    font-size: 10px;
    color: var(--text-muted);
    font-family: var(--font-mono);
}

.gallery-post-no {
    font-size: 10px;
    color: var(--accent);
    font-family: var(--font-mono);
    font-weight: 600;
}

.lightbox-title {
    font-size: 12px;
    color: var(--text-secondary);
    font-family: var(--font-mono);
}

.lightbox-body {
    padding: 8px;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: auto;
}

.lightbox-img {
    max-width: 85vw;
    max-height: 80vh;
    object-fit: contain;
    border-radius: 4px;
}

.btn-tab-action {
    background: transparent;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    font-size: 12px;
    width: 20px;
    height: 20px;
    border-radius: 3px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
}

.btn-tab-action:hover {
    background: var(--bg-card-hover);
    color: var(--text-primary);
}

.btn-tab-close:hover {
    background: var(--danger);
    color: #fff;
}

.sidebar-footer {
    padding: 8px 12px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    background: rgba(0, 0, 0, 0.1);
}

.sidebar-summary {
    font-size: 11px;
    color: var(--text-muted);
}

.sidebar-footer-buttons {
    display: flex;
    gap: 6px;
}

.btn-icon-subtle {
    background: transparent;
    border: none;
    color: var(--text-muted);
    font-size: 11px;
    cursor: pointer;
    padding: 2px 4px;
    border-radius: 3px;
}

.btn-icon-subtle:hover {
    color: var(--text-primary);
    background: var(--bg-card);
}

/* CONTENT AREA */
.content-area {
    flex: 1;
    height: 100%;
    overflow-y: auto;
    background: var(--bg-base);
    padding: 24px 32px;
}

/* CONTAINER DASHBOARD */
.container-dashboard {
    max-width: 960px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 28px;
}

.dashboard-hero {
    background: var(--bg-surface);
    border: 1px solid var(--border-color);
    border-radius: 10px;
    padding: 24px;
    display: flex;
    flex-direction: column;
    gap: 14px;
}

.hero-badge-row {
    display: flex;
    gap: 8px;
}

.hero-title-row {
    display: flex;
    align-items: center;
    gap: 12px;
}

.hero-icon {
    font-size: 32px;
}

.hero-title {
    font-size: 24px;
    font-weight: 700;
    color: var(--text-primary);
}

.hero-rename-group {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 1;
}

.hero-rename-input {
    flex: 1;
    background: var(--bg-input);
    border: 1px solid var(--accent);
    color: var(--text-primary);
    font-size: 20px;
    font-weight: 600;
    padding: 4px 10px;
    border-radius: 6px;
}

.hero-description {
    color: var(--text-secondary);
    font-size: 14px;
    line-height: 1.5;
}

.hero-actions {
    display: flex;
    gap: 10px;
    margin-top: 6px;
}

.dashboard-section {
    display: flex;
    flex-direction: column;
    gap: 12px;
}

.section-heading {
    font-size: 16px;
    font-weight: 600;
    color: var(--text-primary);
}

.section-subheading {
    color: var(--text-muted);
    font-size: 13px;
    margin-top: -6px;
}

.quick-board-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
    gap: 12px;
}

.quick-board-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 12px 14px;
    display: flex;
    align-items: center;
    gap: 10px;
    cursor: pointer;
    transition: all 0.15s ease;
}

.quick-board-card:hover {
    border-color: var(--accent);
    background: var(--bg-card);
    transform: translateY(-1px);
    box-shadow: 0 4px 12px rgba(0, 0, 0, 0.2);
}

.card-emoji {
    font-size: 20px;
}

.card-info {
    display: flex;
    flex-direction: column;
    flex: 1;
    overflow: hidden;
}

.card-code {
    font-family: var(--font-mono);
    font-weight: 700;
    color: var(--accent);
    font-size: 13px;
}

.card-name {
    color: var(--text-secondary);
    font-size: 11px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.card-add-icon {
    font-size: 16px;
    color: var(--text-muted);
    font-weight: bold;
}

.quick-board-card:hover .card-add-icon {
    color: var(--accent);
}

.children-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
    gap: 12px;
}

.child-tab-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    cursor: pointer;
    transition: all 0.15s ease;
}

.child-tab-card:hover {
    border-color: var(--accent);
    background: var(--bg-card);
}

.card-header-line {
    display: flex;
    align-items: center;
    justify-content: space-between;
}

.child-icon {
    font-size: 16px;
}

.child-type-badge {
    font-size: 10px;
    color: var(--text-muted);
    background: var(--bg-base);
    padding: 2px 6px;
    border-radius: 4px;
}

.child-tab-title {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
}

.child-tab-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-top: 4px;
}

.child-open-hint {
    font-size: 11px;
    color: var(--accent);
}

/* TAB CONTENT VIEW */
.tab-content-view {
    max-width: 960px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 24px;
}

.content-header-banner {
    background: var(--bg-surface);
    border: 1px solid var(--border-color);
    border-radius: 10px;
    padding: 20px 24px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
}

.content-header-left {
    display: flex;
    align-items: center;
    gap: 16px;
}

.content-header-icon {
    font-size: 36px;
}

.content-header-text {
    display: flex;
    flex-direction: column;
    gap: 4px;
}

.content-badge-row {
    display: flex;
    gap: 6px;
}

.content-title {
    font-size: 22px;
    font-weight: 700;
    color: var(--text-primary);
}

.content-subtitle {
    color: var(--text-muted);
    font-size: 13px;
}

.content-header-actions {
    display: flex;
    gap: 8px;
}

.milestone-preview-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-color);
    border-radius: 10px;
    padding: 24px;
    display: flex;
    flex-direction: column;
    gap: 14px;
}

.milestone-badge {
    align-self: flex-start;
    background: rgba(94, 168, 50, 0.2);
    color: #79c542;
    border: 1px solid rgba(94, 168, 50, 0.4);
    font-weight: 600;
    font-size: 12px;
    padding: 4px 10px;
    border-radius: 6px;
}

.milestone-next-box {
    background: var(--bg-base);
    border-left: 3px solid var(--accent);
    padding: 12px 16px;
    border-radius: 0 6px 6px 0;
    font-size: 13px;
    line-height: 1.5;
    color: var(--text-secondary);
}

/* EMPTY APP STATE */
.empty-app-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    height: 70vh;
    text-align: center;
    gap: 16px;
}

.empty-icon {
    font-size: 48px;
}

.empty-actions {
    display: flex;
    gap: 12px;
    margin-top: 10px;
}

/* BUTTONS & FORMS */
.btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 6px 12px;
    border-radius: 6px;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    border: 1px solid transparent;
    transition: all 0.15s ease;
}

.btn-sm {
    padding: 4px 8px;
    font-size: 11px;
}

.btn-primary {
    background: var(--accent);
    color: #fff;
}

.btn-primary:hover {
    background: var(--accent-hover);
}

.btn-secondary {
    background: var(--bg-card);
    border-color: var(--border-color);
    color: var(--text-primary);
}

.btn-secondary:hover {
    background: var(--bg-card-hover);
    border-color: var(--text-muted);
}

.btn-outline {
    background: transparent;
    border-color: var(--border-color);
    color: var(--text-secondary);
}

.btn-outline:hover {
    border-color: var(--accent);
    color: var(--accent);
}

.btn-outline-danger {
    background: transparent;
    border-color: rgba(207, 67, 67, 0.4);
    color: #ff7070;
}

.btn-outline-danger:hover {
    background: var(--danger);
    color: #fff;
    border-color: var(--danger);
}

.btn-icon-nav {
    background: transparent;
    border: none;
    color: var(--text-secondary);
    width: 28px;
    height: 28px;
    border-radius: 5px;
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 14px;
}

.btn-icon-nav:hover {
    background: var(--bg-card);
    color: var(--text-primary);
}

/* MODALS */
.modal-backdrop {
    position: fixed;
    top: 0;
    left: 0;
    width: 100vw;
    height: 100vh;
    background: rgba(0, 0, 0, 0.65);
    backdrop-filter: blur(2px);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 1000;
}

.modal-dialog {
    background: var(--bg-surface);
    border: 1px solid var(--border-color);
    border-radius: 10px;
    width: 440px;
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.5);
    display: flex;
    flex-direction: column;
}

.modal-lg {
    width: 580px;
}

.modal-header {
    padding: 14px 18px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
}

.modal-title {
    font-size: 15px;
    font-weight: 700;
    color: var(--text-primary);
}

.btn-close {
    background: transparent;
    border: none;
    color: var(--text-muted);
    font-size: 18px;
    cursor: pointer;
}

.btn-close:hover {
    color: #fff;
}

.modal-body {
    padding: 18px;
    display: flex;
    flex-direction: column;
    gap: 14px;
}

.modal-info-box {
    background: var(--bg-base);
    border-left: 3px solid var(--accent);
    padding: 8px 12px;
    border-radius: 0 4px 4px 0;
    font-size: 12px;
    color: var(--text-secondary);
}

.form-group {
    display: flex;
    flex-direction: column;
    gap: 6px;
}

.form-group label {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
}

.form-control {
    background: var(--bg-input);
    border: 1px solid var(--border-color);
    border-radius: 6px;
    color: var(--text-primary);
    padding: 7px 10px;
    font-size: 13px;
    outline: none;
}

.form-control:focus {
    border-color: var(--accent);
}

.form-help {
    font-size: 11px;
    color: var(--text-muted);
}

.modal-footer {
    padding: 12px 18px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    background: rgba(0, 0, 0, 0.1);
}

/* SCROLLBARS */
::-webkit-scrollbar {
    width: 7px;
    height: 7px;
}

::-webkit-scrollbar-track {
    background: transparent;
}

::-webkit-scrollbar-thumb {
    background: #2d3142;
    border-radius: 4px;
}

::-webkit-scrollbar-thumb:hover {
    background: #3d4257;
}
"#;

#[component]
pub fn App() -> Element {
    let mut tree = use_signal(TabTree::new_with_defaults);
    let settings = use_signal(AppSettings::default);
    let mut active_modal = use_signal(|| None::<ModalType>);
    let renaming_tab = use_signal(|| None::<(TabId, String)>);
    let mut sidebar_collapsed = use_signal(|| false);

    // Global navigation scripts for Ctrl+Tab, j/k post navigation, etc.
    use_effect(move || {
        let script = r#"
            if (!window.__rschan_nav_installed) {
                window.__rschan_nav_installed = true;

                window.__rschan_navigate_next = function() {
                    let cards = Array.from(document.querySelectorAll('.post-card, .thread-card'));
                    if (!cards.length) return;
                    let currIdx = cards.findIndex(c => c.classList.contains('is-focused'));
                    let nextIdx = (currIdx === -1) ? 0 : Math.min(cards.length - 1, currIdx + 1);
                    if (currIdx >= 0 && currIdx !== nextIdx) cards[currIdx].classList.remove('is-focused');
                    cards[nextIdx].classList.add('is-focused');
                    cards[nextIdx].scrollIntoView({ behavior: 'auto', block: 'nearest' });
                };

                window.__rschan_navigate_prev = function() {
                    let cards = Array.from(document.querySelectorAll('.post-card, .thread-card'));
                    if (!cards.length) return;
                    let currIdx = cards.findIndex(c => c.classList.contains('is-focused'));
                    let prevIdx = (currIdx <= 0) ? 0 : currIdx - 1;
                    if (currIdx >= 0 && currIdx !== prevIdx) cards[currIdx].classList.remove('is-focused');
                    cards[prevIdx].classList.add('is-focused');
                    cards[prevIdx].scrollIntoView({ behavior: 'auto', block: 'nearest' });
                };

                window.__rschan_navigate_top = function() {
                    let cards = Array.from(document.querySelectorAll('.post-card, .thread-card'));
                    if (!cards.length) return;
                    let currIdx = cards.findIndex(c => c.classList.contains('is-focused'));
                    if (currIdx >= 0) cards[currIdx].classList.remove('is-focused');
                    cards[0].classList.add('is-focused');
                    cards[0].scrollIntoView({ behavior: 'auto', block: 'nearest' });
                };

                window.__rschan_navigate_bottom = function() {
                    let cards = Array.from(document.querySelectorAll('.post-card, .thread-card'));
                    if (!cards.length) return;
                    let currIdx = cards.findIndex(c => c.classList.contains('is-focused'));
                    if (currIdx >= 0) cards[currIdx].classList.remove('is-focused');
                    let lastIdx = cards.length - 1;
                    cards[lastIdx].classList.add('is-focused');
                    cards[lastIdx].scrollIntoView({ behavior: 'auto', block: 'nearest' });
                };

                window.addEventListener('keydown', (e) => {
                    if (e.ctrlKey && (e.key === 'Tab' || e.key === 'Backtab' || e.code === 'Tab')) {
                        e.preventDefault();
                        return;
                    }

                    // Ignore single key navigation when typing inside input or textarea
                    if (e.target && (e.target.tagName === 'INPUT' || e.target.tagName === 'TEXTAREA' || e.target.isContentEditable)) {
                        return;
                    }

                    if (e.ctrlKey || e.altKey || e.metaKey) return;

                    if (e.key === 'j') {
                        window.__rschan_navigate_next();
                    } else if (e.key === 'k') {
                        window.__rschan_navigate_prev();
                    } else if (e.key === 'g') {
                        window.__rschan_navigate_top();
                    } else if (e.key === 'G') {
                        window.__rschan_navigate_bottom();
                    }
                }, { capture: true });
            }
        "#;
        let _ = document::eval(script);
    });

    // Keyboard navigation and shortcut event handler (Rule 4)
    let mut tree_clone = tree;

    let handle_keydown = move |evt: KeyboardEvent| {
        let key = evt.key();
        let code = evt.code();
        let ctrl = evt.modifiers().ctrl();
        let shift = evt.modifiers().shift();
        let alt = evt.modifiers().alt();

        let is_tab_key = code == Code::Tab
            || key == Key::Tab
            || matches!(key, Key::Character(ref s) if s.eq_ignore_ascii_case("tab") || s.eq_ignore_ascii_case("backtab") || s == "ISO_Left_Tab");

        // Global Ctrl+Tab (next) and Ctrl+Shift+Tab (previous)
        if ctrl && is_tab_key {
            evt.prevent_default();
            if shift {
                tree_clone.write().select_prev();
            } else {
                tree_clone.write().select_next();
            }
            return;
        }

        if ctrl {
            match key {
                // Ctrl+] : Increase indent
                Key::Character(ref c) if c == "]" => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().increase_indent(id);
                    }
                }
                // Ctrl+[ : Decrease indent
                Key::Character(ref c) if c == "[" => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().decrease_indent(id);
                    }
                }
                // Ctrl+ArrowRight : Increase indent
                Key::ArrowRight => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().increase_indent(id);
                    }
                }
                // Ctrl+ArrowLeft : Decrease indent
                Key::ArrowLeft => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().decrease_indent(id);
                    }
                }
                // Ctrl+Shift+Up : Move tab up
                Key::ArrowUp if shift => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().move_up(id);
                    }
                }
                // Ctrl+Shift+Down : Move tab down
                Key::ArrowDown if shift => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().move_down(id);
                    }
                }
                // Ctrl+T: New tab
                Key::Character(ref c) if c.eq_ignore_ascii_case("t") => {
                    if shift {
                        // Ctrl+Shift+T: New container
                        tree_clone.write().add_container(None, "New container".to_string());
                    } else {
                        // Active container parent if selected
                        let active_is_container = tree_clone
                            .read()
                            .get_active_tab()
                            .map(|n| n.is_container())
                            .unwrap_or(false);
                        let parent = if active_is_container {
                            tree_clone.read().active_tab_id
                        } else {
                            None
                        };
                        tree_clone.write().add_tab(parent, "New tab".to_string(), TabKind::Blank);
                    }
                }
                // Ctrl+N: New container
                Key::Character(ref c) if c.eq_ignore_ascii_case("n") => {
                    let active_is_container = tree_clone
                        .read()
                        .get_active_tab()
                        .map(|n| n.is_container())
                        .unwrap_or(false);
                    let parent = if active_is_container {
                        tree_clone.read().active_tab_id
                    } else {
                        None
                    };
                    tree_clone.write().add_container(parent, "New container".to_string());
                }
                // Ctrl+W: Close active tab
                Key::Character(ref c) if c.eq_ignore_ascii_case("w") => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().remove_tab(id);
                    }
                }
                // Ctrl+B: Toggle sidebar
                Key::Character(ref c) if c.eq_ignore_ascii_case("b") => {
                    let current = *sidebar_collapsed.read();
                    sidebar_collapsed.set(!current);
                }
                _ => {}
            }
        } else if alt {
            match key {
                // Alt+ArrowUp : Move tab up
                Key::ArrowUp => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().move_up(id);
                    }
                }
                // Alt+ArrowDown : Move tab down
                Key::ArrowDown => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().move_down(id);
                    }
                }
                // Alt+ArrowRight : Increase indent
                Key::ArrowRight => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().increase_indent(id);
                    }
                }
                // Alt+ArrowLeft : Decrease indent
                Key::ArrowLeft => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().decrease_indent(id);
                    }
                }
                _ => {}
            }
        } else {
            match key {
                // j: Next post / thread in visible view without requiring focus
                Key::Character(ref c) if c == "j" => {
                    let _ = document::eval("if (window.__rschan_navigate_next) window.__rschan_navigate_next();");
                }
                // k: Previous post / thread in visible view without requiring focus
                Key::Character(ref c) if c == "k" => {
                    let _ = document::eval("if (window.__rschan_navigate_prev) window.__rschan_navigate_prev();");
                }
                // g: Jump to top post / thread
                Key::Character(ref c) if c == "g" => {
                    let _ = document::eval("if (window.__rschan_navigate_top) window.__rschan_navigate_top();");
                }
                // G: Jump to bottom post / thread
                Key::Character(ref c) if c == "G" => {
                    let _ = document::eval("if (window.__rschan_navigate_bottom) window.__rschan_navigate_bottom();");
                }
                // Arrow keys for navigating visible tabs in tree style tab list
                Key::ArrowUp => {
                    tree_clone.write().select_prev();
                }
                Key::ArrowDown => {
                    tree_clone.write().select_next();
                }
                Key::ArrowLeft => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().set_collapsed(id, true);
                    }
                }
                Key::ArrowRight => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().set_collapsed(id, false);
                    }
                }
                _ => {}
            }
        }
    };

    rsx! {
        style { "{APP_STYLE}" }
        div {
            class: "app-root",
            tabindex: "0",
            onkeydown: handle_keydown,

            // Top Navigation Bar
            Navbar {
                tree: tree,
                on_new_container: move |parent_id| {
                    tree.write().add_container(parent_id, "New container".to_string());
                },
                on_new_tab: move |parent_id| {
                    tree.write().add_tab(parent_id, "New tab".to_string(), TabKind::Blank);
                },
                on_open_settings: move |_| {
                    active_modal.set(Some(ModalType::Settings));
                },
                sidebar_collapsed: sidebar_collapsed,
            }

            // Main body: Tree Style Tab Sidebar on left + Content Area on right
            div {
                class: "main-wrapper",

                if !*sidebar_collapsed.read() {
                    Sidebar {
                        tree: tree,
                        on_new_container: move |parent_id| {
                            tree.write().add_container(parent_id, "New container".to_string());
                        },
                        on_new_tab: move |parent_id| {
                            tree.write().add_tab(parent_id, "New tab".to_string(), TabKind::Blank);
                        },
                        renaming_tab: renaming_tab,
                    }
                }

                ContentArea {
                    tree: tree,
                    settings: settings,
                    on_new_container: move |parent_id| {
                        tree.write().add_container(parent_id, "New container".to_string());
                    },
                    on_new_tab: move |parent_id| {
                        tree.write().add_tab(parent_id, "New tab".to_string(), TabKind::Blank);
                    },
                }
            }

            // Modal Dialogs
            ModalManager {
                active_modal: active_modal,
                settings: settings,
            }
        }
    }
}
