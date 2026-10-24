use dioxus::prelude::*;
use crate::components::content::ContentArea;
use crate::components::modal::{ModalManager, ModalType};
use crate::components::navbar::Navbar;
use crate::components::sidebar::Sidebar;
use crate::model::command::{parse_key_command, AppCommand, CommandEvent};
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

.badge-unread {
    background: #268bd2;
    color: #ffffff;
    border: 1px solid rgba(38, 139, 210, 0.6);
    font-weight: 700;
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

/* BOTTOM SEARCH BAR (FEATURES / Post Search) */
.bottom-search-bar {
    position: sticky;
    bottom: 0;
    left: 0;
    right: 0;
    z-index: 1000;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 16px;
    background: var(--bg-secondary);
    border-top: 1px solid var(--accent);
    box-shadow: 0 -4px 16px rgba(0, 0, 0, 0.45);
    box-sizing: border-box;
    animation: slideUpSearch 0.15s ease-out;
}

@keyframes slideUpSearch {
    from {
        transform: translateY(100%);
        opacity: 0;
    }
    to {
        transform: translateY(0);
        opacity: 1;
    }
}

.bottom-search-input-wrapper {
    flex: 1;
    display: flex;
    align-items: center;
    background: var(--bg-input);
    border: 1px solid var(--border-color);
    border-radius: 6px;
    padding: 4px 10px;
    gap: 8px;
}

.bottom-search-input-wrapper:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px rgba(76, 114, 214, 0.25);
}

.bottom-search-input {
    flex: 1;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 13px;
    padding: 2px 0;
}

.search-matches-badge {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    background: var(--bg-primary);
    padding: 2px 8px;
    border-radius: 10px;
    white-space: nowrap;
}

.search-matches-badge.has-matches {
    color: var(--accent);
    background: rgba(76, 114, 214, 0.15);
}

.search-nav-btn {
    background: var(--bg-tertiary);
    border: 1px solid var(--border-color);
    color: var(--text-primary);
    border-radius: 4px;
    padding: 5px 10px;
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: center;
    white-space: nowrap;
    transition: background 0.1s ease, color 0.1s ease;
}

.search-nav-btn:hover:not(:disabled) {
    background: var(--accent);
    color: #fff;
}

.search-nav-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
}

.search-close-btn {
    background: transparent;
    border: none;
    color: var(--text-muted);
    font-size: 18px;
    line-height: 1;
    padding: 4px 6px;
    cursor: pointer;
    border-radius: 4px;
}

.search-close-btn:hover {
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-primary);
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
    transition: border-color 0.1s ease;
    width: 100%;
    box-sizing: border-box;
    font-size: calc(13px * var(--post-font-scale, 1));
}

.thread-card:hover {
    border-color: #3f455d;
}

.thread-card,
.thread-card:focus,
.thread-card:focus-visible {
    outline: none !important;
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

.post-content-layout:has(.is-expanded-inline),
.post-content-layout.is-expanded-layout,
.thread-op-wrapper:has(.is-expanded-inline),
.thread-op-wrapper.is-expanded-layout {
    flex-direction: column;
    gap: 12px;
}

.post-file-box {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-width: 260px;
    width: fit-content;
    flex-shrink: 0;
    align-items: flex-start;
}

.post-file-box:has(.is-expanded-inline),
.post-file-box.is-expanded-file-box {
    max-width: 100% !important;
    width: 100%;
    align-items: flex-start;
}

.file-meta-line {
    display: flex;
    flex-direction: column;
    font-size: calc(11px * var(--post-font-scale, 1));
    line-height: 1.2;
    max-width: 260px;
}

.file-name-label {
    color: var(--accent-hover);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
    cursor: pointer;
    max-width: 260px;
    font-size: calc(11px * var(--post-font-scale, 1));
}

.file-name-label:hover {
    text-decoration: underline;
}

.file-dimensions {
    color: var(--text-muted);
    font-size: calc(10px * var(--post-font-scale, 1));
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
    width: fit-content;
    max-width: 100%;
    align-self: flex-start;
    line-height: 0;
}

.file-thumb-container:has(.is-expanded-inline),
.file-thumb-container.is-expanded-container {
    max-width: 100%;
    width: auto;
    border-color: transparent;
    background: transparent;
    align-self: flex-start;
}

.file-thumb-container:hover .file-thumbnail:not(.is-expanded-inline) {
    opacity: 0.88;
}

.file-thumbnail {
    display: block;
    max-width: 250px;
    max-height: 200px;
    width: auto;
    height: auto;
    object-fit: contain;
}

.file-thumbnail.is-expanded-inline {
    display: block;
    max-width: min(100%, calc(100vw - 320px));
    max-height: calc(100vh - 180px);
    width: auto;
    height: auto;
    object-fit: contain;
    border-radius: 6px;
    box-shadow: 0 4px 24px rgba(0, 0, 0, 0.6);
    cursor: zoom-out;
    transform: none !important;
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
    line-height: 1.2;
}

.video-tag-overlay {
    position: absolute;
    bottom: 4px;
    right: 4px;
    background: rgba(45, 115, 235, 0.9);
    color: #fff;
    font-size: 9px;
    font-weight: 700;
    padding: 2px 6px;
    border-radius: 3px;
    letter-spacing: 0.5px;
    pointer-events: none;
    line-height: 1.2;
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.5);
}

.file-thumb-container.is-expanded-container {
    border-radius: 6px;
    box-shadow: 0 4px 24px rgba(0, 0, 0, 0.6);
    overflow: hidden;
}

.file-video.is-expanded-inline {
    display: block;
    max-width: min(100%, calc(100vw - 320px));
    max-height: calc(100vh - 180px);
    width: auto;
    height: auto;
    object-fit: contain;
    background: #000;
    transform: translateZ(0);
    will-change: transform;
    contain: content;
}

.lightbox-video {
    max-width: 94vw;
    max-height: calc(96vh - 54px);
    width: auto;
    height: auto;
    object-fit: contain;
    border-radius: 4px;
    background: #000;
    transform: translateZ(0);
    will-change: transform;
    contain: content;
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
    font-size: calc(12px * var(--post-font-scale, 1));
}

.post-no-badge {
    color: var(--text-muted);
    font-family: var(--font-mono);
    font-size: calc(11px * var(--post-font-scale, 1));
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
    font-size: calc(11px * var(--post-font-scale, 1));
}

.post-user-id {
    background: var(--bg-card);
    color: #a0a8be;
    font-family: var(--font-mono);
    font-size: calc(10px * var(--post-font-scale, 1));
    padding: 1px 4px;
    border-radius: 3px;
    border: 1px solid var(--border-subtle);
}

.post-date-time {
    color: var(--text-muted);
    font-size: calc(11px * var(--post-font-scale, 1));
}

.thread-subject {
    color: #89a8ff;
    font-size: calc(16px * var(--post-font-scale, 1));
    font-weight: 700;
    line-height: 1.3;
}

.post-comment-body {
    color: var(--text-primary);
    font-size: calc(13px * var(--post-font-scale, 1));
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
    font-size: calc(12px * var(--post-font-scale, 1));
}

.stat-separator {
    color: var(--border-color);
}

.omitted-posts-banner {
    background: var(--bg-card);
    border: 1px dashed var(--border-color);
    border-radius: 6px;
    padding: 6px 12px;
    font-size: calc(12px * var(--post-font-scale, 1));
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
    font-size: calc(12px * var(--post-font-scale, 1));
}

.reply-header {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: calc(11px * var(--post-font-scale, 1));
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
    font-size: calc(12px * var(--post-font-scale, 1));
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
    max-width: 96vw;
    max-height: 96vh;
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
    transition: border-color 0.1s ease;
    width: 100%;
    box-sizing: border-box;
    font-size: calc(13px * var(--post-font-scale, 1));
}

.post-card.is-op {
    background: #1b1e2a;
    border-color: #31374a;
}

.post-card.is-reply {
    background: var(--bg-surface);
}

.post-card,
.post-card:focus,
.post-card:focus-visible {
    outline: none !important;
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

.post-card.is-deleted-post {
    opacity: 0.85;
    border-left: 3px solid #d9534f;
}

.post-deleted-badge {
    background-color: #d9534f !important;
    color: #fff !important;
    font-weight: bold;
    border-radius: 3px;
}

.post-subject-line {
    color: #89a8ff;
    font-size: calc(15px * var(--post-font-scale, 1));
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
    font-size: calc(11px * var(--post-font-scale, 1));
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
    width: 100%;
    height: 100%;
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
    max-width: 94vw;
    max-height: calc(96vh - 54px);
    width: auto;
    height: auto;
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
    overflow: hidden;
    background: var(--bg-base);
    padding: 0;
    position: relative;
}

/* TAB PANES (Rule 6: State & Position Preservation) */
.tab-pane-container {
    width: 100%;
    height: 100%;
    overflow-y: auto;
    overflow-x: hidden;
    padding: 20px 28px;
    box-sizing: border-box;
    -webkit-overflow-scrolling: touch;
    overscroll-behavior-y: contain;
    transform: translateZ(0);
}

.tab-pane-container.is-active {
    position: relative;
    visibility: visible;
    pointer-events: auto;
}

.tab-pane-container.is-inactive {
    position: absolute;
    top: 0;
    left: 0;
    width: 100%;
    height: 0;
    overflow: hidden;
    visibility: hidden;
    pointer-events: none;
    z-index: -1;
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

.btn-success {
    background: #1b5e20;
    border: 1px solid #2e7d32;
    color: #a5d6a7;
}

.btn-success:hover {
    background: #2e7d32;
    color: #fff;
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
    let mut tree = use_signal(TabTree::load_or_default);
    let mut settings = use_signal(AppSettings::load_or_default);
    let mut active_modal = use_signal(|| None::<ModalType>);
    let mut renaming_tab = use_signal(|| None::<(TabId, String)>);
    let mut sidebar_collapsed = use_signal(|| false);
    let mut post_font_scale = use_signal(|| settings.peek().post_font_scale);

    let mut command_bus = use_signal(|| None::<CommandEvent>);
    let mut next_cmd_id = use_signal(|| 1u64);
    provide_context(command_bus);

    // Automatically persist tab tree state to disk whenever tree changes
    let tree_persist = tree;
    use_effect(move || {
        let snapshot = tree_persist.read().clone();
        let _ = snapshot.save_session();
    });

    // Reactive signal tracking active tab focus: whenever active_tab_id changes,
    // immediately focus the active tab pane container directly after Dioxus diff/mount
    let mut last_focused_tab = use_signal(|| None::<TabId>);
    use_effect(move || {
        let active_id = tree.read().active_tab_id;
        if *last_focused_tab.peek() != active_id {
            last_focused_tab.set(active_id);
            let _ = document::eval("if (window.__rschan_focus_content) window.__rschan_focus_content();");
        }
    });

    // Automatically persist application settings to disk whenever settings change
    let settings_persist = settings;
    use_effect(move || {
        let snapshot = settings_persist.read().clone();
        let _ = snapshot.save();
    });

    // Automatically migrate any legacy flat thread files into dedicated thread archive folders
    let storage_dir_migrate = settings.read().storage_directory.clone();
    use_effect(move || {
        let dir = storage_dir_migrate.clone();
        crate::model::api::client::migrate_legacy_archives(&dir);
    });

    // Capture Ctrl+Tab & Ctrl+Shift+Tab in webview to prevent browser stealing focus
    use_effect(move || {
        let media_port = crate::model::api::get_media_server_port();
        let port_script = format!("window.__rschan_media_server_port = {};", media_port);
        let _ = document::eval(&port_script);

        let script = r#"
            if (!window.__rschan_tab_capture_installed) {
                window.__rschan_tab_capture_installed = true;

                window.__rschan_scroll_card_into_view = function(card, direction) {
                    if (!card) return;
                    let pane = card.closest('.tab-pane-container') || document.querySelector('.tab-pane-container.is-active') || document.querySelector('.content-area') || window;
                    let paneRect = (pane === window || !pane.getBoundingClientRect)
                        ? { top: 0, bottom: window.innerHeight, height: window.innerHeight }
                        : pane.getBoundingClientRect();

                    let expandedMedia = card.querySelector('.file-thumbnail.is-expanded-inline, .file-video.is-expanded-inline');
                    if (expandedMedia) {
                        let cardRect = card.getBoundingClientRect();
                        let mediaRect = expandedMedia.getBoundingClientRect();

                        // How much to scroll so that the top of the card is neatly in view with top margin
                        let diffTop = (cardRect.top - paneRect.top) - 10;
                        let projectedMediaBottom = mediaRect.bottom - diffTop;

                        // If aligning card top would push bottom of image off-screen, but the image fits within the pane:
                        if (projectedMediaBottom > paneRect.bottom - 12 && mediaRect.height <= paneRect.height - 24) {
                            // Align bottom of image so it is fully visible above bottom of pane
                            let diffBottom = (mediaRect.bottom - paneRect.bottom) + 12;
                            if (pane === window || pane.scrollTop === undefined) {
                                window.scrollBy(0, diffBottom);
                            } else {
                                pane.scrollTop += diffBottom;
                            }
                        } else {
                            // Align top of card/image with comfortable top margin
                            if (pane === window || pane.scrollTop === undefined) {
                                window.scrollBy(0, diffTop);
                            } else {
                                pane.scrollTop += diffTop;
                            }
                        }
                    } else {
                        card.scrollIntoView({ behavior: 'auto', block: 'nearest' });
                    }
                };

                window.__rschan_navigate_next = function() {
                    let activePane = document.querySelector('.tab-pane-container.is-active') || document.querySelector('.content-area') || document;
                    let cards = Array.from(activePane.querySelectorAll('.post-card, .thread-card, .gallery-item-card'));
                    if (!cards.length) return;
                    let currIdx = cards.findIndex(c => c.classList.contains('is-focused'));
                    let nextIdx = (currIdx === -1) ? 0 : Math.min(cards.length - 1, currIdx + 1);
                    if (currIdx >= 0 && currIdx !== nextIdx) cards[currIdx].classList.remove('is-focused');
                    cards[nextIdx].classList.add('is-focused');
                    window.__rschan_scroll_card_into_view(cards[nextIdx], 'down');
                };

                window.__rschan_navigate_prev = function() {
                    let activePane = document.querySelector('.tab-pane-container.is-active') || document.querySelector('.content-area') || document;
                    let cards = Array.from(activePane.querySelectorAll('.post-card, .thread-card, .gallery-item-card'));
                    if (!cards.length) return;
                    let currIdx = cards.findIndex(c => c.classList.contains('is-focused'));
                    let prevIdx = (currIdx <= 0) ? 0 : currIdx - 1;
                    if (currIdx >= 0 && currIdx !== prevIdx) cards[currIdx].classList.remove('is-focused');
                    cards[prevIdx].classList.add('is-focused');
                    window.__rschan_scroll_card_into_view(cards[prevIdx], 'up');
                };

                window.__rschan_navigate_top = function() {
                    let activePane = document.querySelector('.tab-pane-container.is-active') || document.querySelector('.content-area') || document;
                    let cards = Array.from(activePane.querySelectorAll('.post-card, .thread-card, .gallery-item-card'));
                    if (!cards.length) return;
                    let currIdx = cards.findIndex(c => c.classList.contains('is-focused'));
                    if (currIdx >= 0) cards[currIdx].classList.remove('is-focused');
                    cards[0].classList.add('is-focused');
                    window.__rschan_scroll_card_into_view(cards[0], 'start');
                };

                window.__rschan_navigate_bottom = function() {
                    let activePane = document.querySelector('.tab-pane-container.is-active') || document.querySelector('.content-area') || document;
                    let cards = Array.from(activePane.querySelectorAll('.post-card, .thread-card, .gallery-item-card'));
                    if (!cards.length) return;
                    let currIdx = cards.findIndex(c => c.classList.contains('is-focused'));
                    if (currIdx >= 0) cards[currIdx].classList.remove('is-focused');
                    let lastIdx = cards.length - 1;
                    cards[lastIdx].classList.add('is-focused');
                    window.__rschan_scroll_card_into_view(cards[lastIdx], 'end');
                    let unreadBadge = activePane.querySelector('.btn-new-posts-badge');
                    if (unreadBadge) unreadBadge.click();
                };

                window.__rschan_prepare_refresh = function() {
                    let pane = document.querySelector('.tab-pane-container.is-active') || document.querySelector('.content-area') || document.documentElement;
                    let scrollTop = pane.scrollTop || window.scrollY || 0;
                    let scrollHeight = pane.scrollHeight || document.documentElement.scrollHeight || 0;
                    let clientHeight = pane.clientHeight || window.innerHeight || 0;
                    let atBottom = (scrollTop + clientHeight) >= (scrollHeight - 100);

                    let cards = Array.from(pane.querySelectorAll('.post-card'));
                    let lastSelected = cards.length > 0 && cards[cards.length - 1].classList.contains('is-focused');

                    window.__rschan_follow_bottom_pending = atBottom || lastSelected;
                };

                window.__rschan_scroll_to_bottom_post = function(targetPostNo, forceFollow) {
                    let shouldFollow = forceFollow || window.__rschan_follow_bottom_pending;
                    if (!shouldFollow) {
                        return;
                    }
                    window.__rschan_follow_bottom_pending = false;

                    let attempts = 0;
                    let check = function() {
                        let activePane = document.querySelector('.tab-pane-container.is-active') || document.querySelector('.content-area') || document;
                        let card = targetPostNo ? activePane.querySelector('#post-' + targetPostNo) : null;
                        if (!card && attempts >= 15) {
                            let cards = Array.from(activePane.querySelectorAll('.post-card, .thread-card'));
                            if (cards.length > 0) {
                                card = cards[cards.length - 1];
                            }
                        }
                        if (card) {
                            if (window.__rschan_focus_card) window.__rschan_focus_card(card);
                            if (window.__rschan_scroll_card_into_view) {
                                window.__rschan_scroll_card_into_view(card, 'auto');
                            } else {
                                card.scrollIntoView({ behavior: 'auto', block: 'end' });
                            }
                            let scrollTarget = activePane.scrollTop !== undefined ? activePane : document.documentElement;
                            if (scrollTarget.scrollTo) {
                                scrollTarget.scrollTo({ top: scrollTarget.scrollHeight, behavior: 'auto' });
                            } else {
                                scrollTarget.scrollTop = scrollTarget.scrollHeight;
                            }
                            let selectBtn = activePane.querySelector('.btn-select-last-post');
                            if (selectBtn) {
                                selectBtn.click();
                            }
                            let unreadBadge = activePane.querySelector('.btn-new-posts-badge');
                            if (unreadBadge) {
                                unreadBadge.click();
                            }
                        } else if (attempts < 30) {
                            attempts++;
                            requestAnimationFrame(check);
                        }
                    };
                    check();
                };

                window.addEventListener('scroll', function(e) {
                    let target = e.target;
                    if (target && target.classList && (target.classList.contains('tab-pane-container') || target.classList.contains('content-area'))) {
                        if (target.scrollHeight - target.scrollTop - target.clientHeight < 60) {
                            let badge = target.querySelector('.btn-new-posts-badge');
                            if (badge) badge.click();
                        }
                    }
                }, true);

                window.__rschan_focus_card = function(card) {
                    if (!card) return;
                    let pane = card.closest('.tab-pane-container') || document.querySelector('.tab-pane-container.is-active') || document;
                    pane.querySelectorAll('.post-card.is-focused, .thread-card.is-focused').forEach(el => {
                        if (el !== card) el.classList.remove('is-focused');
                    });
                    card.classList.add('is-focused');
                };

                window.__rschan_scroll_to_fit = function(el) {
                    if (!el) return;
                    let card = el.closest('.post-card, .thread-card') || el;
                    window.__rschan_scroll_card_into_view(card, 'auto');
                };

                window.__rschan_scroll_board_to_top = function() {
                    let pane = document.querySelector('.tab-pane-container.is-active') || document.querySelector('.board-view-container')?.closest('.tab-pane-container') || document.querySelector('.tab-pane-container');
                    if (pane) {
                        pane.scrollTop = 0;
                        if (pane.scrollTo) pane.scrollTo({ top: 0, behavior: 'auto' });
                    }
                    if (window.scrollTo) window.scrollTo({ top: 0, behavior: 'auto' });
                };

                window.__rschan_focus_content = function() {
                    let active = document.activeElement;
                    if (active && (active.classList?.contains('tab-rename-input') || active.classList?.contains('hero-rename-input') || active.tagName === 'INPUT' || active.tagName === 'TEXTAREA')) {
                        return;
                    }
                    let pane = document.querySelector('.tab-pane-container.is-active') || document.querySelector('.board-view-container')?.closest('.tab-pane-container');
                    let appRoot = document.querySelector('.app-root');

                    if (pane) {
                        pane.setAttribute('tabindex', '-1');
                        pane.focus({ preventScroll: true });
                    } else if (appRoot) {
                        appRoot.focus({ preventScroll: true });
                    }
                };

                window.__rschan_to_video_src = function(src) {
                    if (!src) return '';
                    let port = window.__rschan_media_server_port;
                    if (!port) return src;
                    if (src.startsWith('archive://file')) {
                        return 'http://127.0.0.1:' + port + '/file' + src.slice('archive://file'.length);
                    } else if (src.startsWith('archive://localhost')) {
                        return 'http://127.0.0.1:' + port + '/file' + src.slice('archive://localhost'.length);
                    } else if (src.startsWith('archive://')) {
                        return 'http://127.0.0.1:' + port + '/file/' + src.slice('archive://'.length).replace(/^\/+/, '');
                    }
                    return src;
                };

                window.__rschan_attach_img_retry = function(img) {
                    if (!img || img.__has_retry) return;
                    img.__has_retry = true;
                    let retries = 0;

                    let scheduleRetry = function() {
                        if (retries < 12) {
                            retries++;
                            setTimeout(() => {
                                let base = img.src.split('?')[0];
                                img.src = base + '?retry=' + Date.now();
                            }, 350 * Math.min(retries, 4));
                        }
                    };

                    img.addEventListener('error', scheduleRetry);
                    img.addEventListener('load', function() {
                        if (img.naturalWidth <= 1 && img.naturalHeight <= 1) {
                            scheduleRetry();
                        }
                    });

                    if (img.complete && img.naturalWidth <= 1 && img.naturalHeight <= 1) {
                        scheduleRetry();
                    }
                };

                window.__rschan_attach_video_loop_guard = function(video) {
                    if (!video || video.__has_loop_guard) return;
                    video.__has_loop_guard = true;
                    video.loop = false;

                    let lastPlaybackTime = 0;
                    let isLooping = false;

                    video.addEventListener('timeupdate', function() {
                        let curr = video.currentTime;
                        let dur = video.duration;
                        if (!dur || !isFinite(dur) || isLooping) {
                            lastPlaybackTime = curr;
                            return;
                        }

                        let endThreshold = Math.min(0.75, dur * 0.15);
                        let minPlayTime = Math.min(1.0, dur * 0.3);

                        // Guard against premature reset to 0 in middle of playback
                        if (curr < 0.35 && lastPlaybackTime > minPlayTime && lastPlaybackTime < dur - endThreshold) {
                            console.log(`[RSCHAN VIDEO] Intercepted premature loop at ${lastPlaybackTime.toFixed(2)}s / ${dur.toFixed(2)}s. Resuming playback!`);
                            video.currentTime = lastPlaybackTime;
                            video.play().catch(() => {});
                            return;
                        }

                        lastPlaybackTime = curr;
                    });

                    video.addEventListener('seeking', function() {
                        lastPlaybackTime = video.currentTime;
                    });

                    video.addEventListener('ended', function() {
                        if (isLooping) return;
                        let curr = video.currentTime;
                        let dur = video.duration;

                        let endThreshold = (dur && isFinite(dur)) ? Math.min(0.75, dur * 0.15) : 0.75;

                        // If 'ended' fired prematurely before reaching the actual end of duration
                        if (dur && isFinite(dur) && curr < dur - endThreshold) {
                            console.log(`[RSCHAN VIDEO] Premature ended event fired at ${curr.toFixed(2)}s / ${dur.toFixed(2)}s. Resuming playback!`);
                            video.play().catch(() => {});
                            return;
                        }

                        // True end of stream: seamless loop back to start
                        isLooping = true;
                        lastPlaybackTime = 0;
                        video.currentTime = 0;
                        video.play().catch(() => {}).finally(() => {
                            isLooping = false;
                        });
                    });
                };

                let imgObserver = new MutationObserver(mutations => {
                    for (let m of mutations) {
                        for (let node of m.addedNodes) {
                            if (node.nodeType === 1) {
                                if (node.tagName === 'VIDEO') {
                                    window.__rschan_attach_video_loop_guard(node);
                                } else if (node.querySelectorAll) {
                                    node.querySelectorAll('video').forEach(window.__rschan_attach_video_loop_guard);
                                }
                                if (node.tagName === 'IMG' && (node.classList.contains('file-thumbnail') || node.classList.contains('reply-img') || node.classList.contains('gallery-thumb-img') || node.classList.contains('country-flag-icon'))) {
                                    window.__rschan_attach_img_retry(node);
                                } else if (node.querySelectorAll) {
                                    node.querySelectorAll('img.file-thumbnail, img.reply-img, img.gallery-thumb-img, img.country-flag-icon').forEach(window.__rschan_attach_img_retry);
                                }
                            }
                        }
                    }
                });
                if (document.body) {
                    imgObserver.observe(document.body, { childList: true, subtree: true });
                    document.querySelectorAll('img.file-thumbnail, img.reply-img, img.gallery-thumb-img, img.country-flag-icon').forEach(window.__rschan_attach_img_retry);
                    document.querySelectorAll('video').forEach(window.__rschan_attach_video_loop_guard);
                }

                window.__rschan_toggle_inline_expand_img = function(img) {
                    if (!img) return;
                    let fullSrc = img.getAttribute('data-full-src');
                    let thumbSrc = img.getAttribute('data-thumb-src');
                    let encSrc = img.getAttribute('data-enc-src');
                    let isVideo = img.getAttribute('data-is-video') === 'true' || (fullSrc && (fullSrc.toLowerCase().includes('.webm') || fullSrc.toLowerCase().includes('.mp4')));
                    if (!fullSrc) return;

                    let container = img.closest('.file-thumb-container') || img.parentElement;
                    let box = img.closest('.post-file-box');
                    let layout = img.closest('.post-content-layout, .thread-op-wrapper');

                    if (isVideo) {
                        let existingVideo = container ? container.querySelector('.file-video') : null;
                        if (existingVideo) {
                            existingVideo.pause();
                            existingVideo.removeAttribute('src');
                            existingVideo.load();
                            existingVideo.remove();
                            img.style.display = '';
                            img.classList.remove('is-expanded-inline');
                            if (container) container.classList.remove('is-expanded-container');
                            if (box) box.classList.remove('is-expanded-file-box');
                            if (layout) layout.classList.remove('is-expanded-layout');
                        } else {
                            img.style.display = 'none';
                            img.classList.add('is-expanded-inline');
                            let video = document.createElement('video');
                            video.className = 'file-video is-expanded-inline';
                            video.controls = true;
                            video.autoplay = true;
                            video.playsInline = true;
                            video.preload = 'auto';
                            window.__rschan_attach_video_loop_guard(video);
                            video.onclick = function(e) {
                                e.stopPropagation();
                            };
                            if (container) {
                                container.classList.add('is-expanded-container');
                                container.appendChild(video);
                            }
                            if (box) box.classList.add('is-expanded-file-box');
                            if (layout) layout.classList.add('is-expanded-layout');
                            video.src = window.__rschan_to_video_src(fullSrc);
                            video.onloadedmetadata = function() {
                                window.__rschan_scroll_to_fit(video);
                            };
                            requestAnimationFrame(() => window.__rschan_scroll_to_fit(video));
                        }
                    } else {
                        if (img.classList.contains('is-expanded-inline')) {
                            img.classList.remove('is-expanded-inline');
                            if (container) container.classList.remove('is-expanded-container');
                            if (thumbSrc) img.src = thumbSrc;
                            if (box) box.classList.remove('is-expanded-file-box');
                            if (layout) layout.classList.remove('is-expanded-layout');
                        } else {
                            img.classList.add('is-expanded-inline');
                            if (container) container.classList.add('is-expanded-container');
                            if (box) box.classList.add('is-expanded-file-box');
                            if (layout) layout.classList.add('is-expanded-layout');

                            img.onerror = function() {
                                if (img.classList.contains('is-expanded-inline')) {
                                    setTimeout(() => {
                                        if (img.classList.contains('is-expanded-inline')) {
                                            img.src = fullSrc.split('?')[0] + '?retry=' + Date.now();
                                        }
                                    }, 800);
                                }
                            };

                            let isGif = fullSrc.toLowerCase().includes('.gif');
                            if (isGif) {
                                let preloader = new Image();
                                preloader.src = fullSrc;
                                if (preloader.decode) {
                                    preloader.decode().then(() => {
                                        img.src = fullSrc;
                                        window.__rschan_scroll_to_fit(img);
                                    }).catch(() => {
                                        img.src = fullSrc;
                                        window.__rschan_scroll_to_fit(img);
                                    });
                                } else {
                                    preloader.onload = function() {
                                        img.src = fullSrc;
                                        window.__rschan_scroll_to_fit(img);
                                    };
                                }
                            } else {
                                img.src = fullSrc;
                                if (img.complete && img.naturalHeight > 0) {
                                    window.__rschan_scroll_to_fit(img);
                                } else {
                                    img.onload = function() {
                                        window.__rschan_scroll_to_fit(img);
                                    };
                                }
                            }
                            requestAnimationFrame(() => window.__rschan_scroll_to_fit(img));
                        }
                    }
                };

                window.__rschan_toggle_inline_expand = function() {
                    let activePane = document.querySelector('.tab-pane-container.is-active') || document.querySelector('.content-area') || document;
                    let focusedCard = activePane.querySelector('.post-card.is-focused, .thread-card.is-focused') || activePane.querySelector('.post-card, .thread-card');
                    if (!focusedCard) return;
                    let img = focusedCard.querySelector('.file-thumbnail');
                    if (img) window.__rschan_toggle_inline_expand_img(img);
                };

                window.__rschan_toggle_all_inline_expand = function() {
                    let activePane = document.querySelector('.tab-pane-container.is-active') || document.querySelector('.content-area') || document;
                    let images = Array.from(activePane.querySelectorAll('.file-thumbnail'));
                    if (!images.length) return;

                    // 1. Identify currently selected post (or topmost visible post) to anchor
                    let selectedPost = activePane.querySelector('.post-card.is-focused, .thread-card.is-focused');
                    if (!selectedPost) {
                        let paneRect = activePane.getBoundingClientRect ? activePane.getBoundingClientRect() : { top: 0, bottom: window.innerHeight };
                        let allCards = Array.from(activePane.querySelectorAll('.post-card, .thread-card'));
                        selectedPost = allCards.find(card => {
                            let r = card.getBoundingClientRect();
                            return r.bottom > paneRect.top && r.top < paneRect.bottom;
                        }) || allCards[0];
                    }

                    // Record initial viewport offset
                    let initialTop = selectedPost ? selectedPost.getBoundingClientRect().top : null;

                    // Determine scroll container
                    let scrollContainer = (activePane.scrollHeight > activePane.clientHeight)
                        ? activePane
                        : (document.querySelector('.content-area') || document.documentElement || window);

                    let allExpanded = images.every(img => img.classList.contains('is-expanded-inline'));

                    images.forEach(img => {
                        let fullSrc = img.getAttribute('data-full-src');
                        let thumbSrc = img.getAttribute('data-thumb-src');
                        let encSrc = img.getAttribute('data-enc-src');
                        let isVideo = img.getAttribute('data-is-video') === 'true' || (fullSrc && (fullSrc.endsWith('.webm') || fullSrc.endsWith('.mp4')));
                        if (!fullSrc) return;

                        let container = img.closest('.file-thumb-container') || img.parentElement;
                        let box = img.closest('.post-file-box');
                        let layout = img.closest('.post-content-layout, .thread-op-wrapper');

                        if (allExpanded) {
                            if (isVideo) {
                                let video = container ? container.querySelector('.file-video') : null;
                                if (video) {
                                    video.pause();
                                    video.removeAttribute('src');
                                    video.load();
                                    video.remove();
                                }
                                img.style.display = '';
                            } else {
                                if (thumbSrc) img.src = thumbSrc;
                            }
                            img.classList.remove('is-expanded-inline');
                            if (box) box.classList.remove('is-expanded-file-box');
                            if (layout) layout.classList.remove('is-expanded-layout');
                        } else {
                            if (isVideo) {
                                let video = container ? container.querySelector('.file-video') : null;
                                if (!video) {
                                    img.style.display = 'none';
                                    let v = document.createElement('video');
                                    v.className = 'file-video is-expanded-inline';
                                    v.controls = true;
                                    v.autoplay = true;
                                    v.playsInline = true;
                                    v.preload = 'auto';
                                    window.__rschan_attach_video_loop_guard(v);
                                    v.onclick = function(e) {
                                        e.stopPropagation();
                                    };
                                    if (container) container.appendChild(v);
                                    v.src = window.__rschan_to_video_src(fullSrc);
                                }
                            } else {
                                let isGif = fullSrc.toLowerCase().includes('.gif');
                                if (isGif && !img.src.includes(fullSrc)) {
                                    let preloader = new Image();
                                    preloader.src = fullSrc;
                                    if (preloader.decode) {
                                        preloader.decode().then(() => { img.src = fullSrc; }).catch(() => { img.src = fullSrc; });
                                    } else {
                                        preloader.onload = () => { img.src = fullSrc; };
                                    }
                                } else {
                                    img.src = fullSrc;
                                }
                            }
                            img.classList.add('is-expanded-inline');
                            if (box) box.classList.add('is-expanded-file-box');
                            if (layout) layout.classList.add('is-expanded-layout');
                        }
                    });

                    // 2. Keep the currently selected post strictly in view
                    if (selectedPost && initialTop !== null) {
                        function anchorSelected() {
                            if (!selectedPost) return;
                            let currentTop = selectedPost.getBoundingClientRect().top;
                            let diff = currentTop - initialTop;
                            if (Math.abs(diff) > 2) {
                                if (scrollContainer === window) {
                                    window.scrollBy(0, diff);
                                } else if (scrollContainer && scrollContainer.scrollTop !== undefined) {
                                    scrollContainer.scrollTop += diff;
                                }
                            }
                        }

                        anchorSelected();
                        requestAnimationFrame(() => {
                            anchorSelected();
                            requestAnimationFrame(anchorSelected);
                        });
                    }
                };

                window.__rschan_close_inline_expand = function() {
                    let activePane = document.querySelector('.tab-pane-container.is-active') || document.querySelector('.content-area') || document;
                    let videos = activePane.querySelectorAll('.file-video');
                    videos.forEach(v => {
                        v.pause();
                        v.removeAttribute('src');
                        v.load();
                        v.remove();
                    });
                    let containers = activePane.querySelectorAll('.file-thumb-container.is-expanded-container');
                    containers.forEach(c => c.classList.remove('is-expanded-container'));
                    let expanded = activePane.querySelectorAll('.file-thumbnail.is-expanded-inline');
                    expanded.forEach(img => {
                        img.style.display = '';
                        img.classList.remove('is-expanded-inline');
                        let thumb = img.getAttribute('data-thumb-src');
                        if (thumb) img.src = thumb;
                        let box = img.closest('.post-file-box');
                        if (box) box.classList.remove('is-expanded-file-box');
                        let layout = img.closest('.post-content-layout, .thread-op-wrapper');
                        if (layout) layout.classList.remove('is-expanded-layout');
                    });
                };

                window.__rschan_toggle_video_playback = function() {
                    let activePane = document.querySelector('.tab-pane-container.is-active') || document.querySelector('.content-area') || document;
                    let video = activePane.querySelector('.lightbox-video, .file-video.is-expanded-inline, video');
                    if (!video) return;
                    if (video.paused) {
                        video.play();
                    } else {
                        video.pause();
                    }
                };

                window.__rschan_toggle_video_mute = function() {
                    let activePane = document.querySelector('.tab-pane-container.is-active') || document.querySelector('.content-area') || document;
                    let video = activePane.querySelector('.lightbox-video, .file-video.is-expanded-inline, video');
                    if (!video) return;
                    video.muted = !video.muted;
                };

                window.__rschan_open_search = function() {
                    let activePane = document.querySelector('.tab-pane-container.is-active');
                    let btn = activePane ? activePane.querySelector('.btn-trigger-open-search') : document.querySelector('.btn-trigger-open-search');
                    if (btn) {
                        btn.click();
                    } else {
                        let pane = document.querySelector('.tab-pane-container.is-active');
                        let el = pane ? pane.querySelector('.bottom-search-input') : document.querySelector('.bottom-search-input');
                        if (el) {
                            el.focus();
                            el.select();
                        }
                    }
                };

                window.addEventListener('keydown', (e) => {
                    let active = document.activeElement;
                    let tag = active ? active.tagName : '';
                    let isInput = tag === 'INPUT' || tag === 'TEXTAREA' || (active && active.isContentEditable);

                    if (!isInput && !e.ctrlKey && !e.altKey && !e.metaKey) {
                        if (e.key === '/' || e.code === 'Slash') {
                            e.preventDefault();
                            let activePane = document.querySelector('.tab-pane-container.is-active');
                            let btn = activePane ? activePane.querySelector('.btn-trigger-open-search') : document.querySelector('.btn-trigger-open-search');
                            if (btn) {
                                btn.click();
                            } else if (window.__rschan_open_search) {
                                window.__rschan_open_search();
                            }
                            return;
                        }
                    }

                    if (!isInput && (e.ctrlKey || e.metaKey) && !e.altKey && (e.key === 'f' || e.key === 'F' || e.code === 'KeyF')) {
                        e.preventDefault();
                        let activePane = document.querySelector('.tab-pane-container.is-active');
                        let btn = activePane ? activePane.querySelector('.btn-trigger-open-search') : document.querySelector('.btn-trigger-open-search');
                        if (btn) {
                            btn.click();
                        } else if (window.__rschan_open_search) {
                            window.__rschan_open_search();
                        }
                        return;
                    }

                    if ((e.ctrlKey || e.metaKey) && !e.altKey && (e.key === '=' || e.key === '+' || e.key === '-' || e.key === '_' || e.key === '0' || e.code === 'Equal' || e.code === 'Minus' || e.code === 'Digit0' || e.code === 'NumpadAdd' || e.code === 'NumpadSubtract' || e.code === 'Numpad0')) {
                        e.preventDefault();
                    }

                    if (!isInput) {
                        let appRoot = document.querySelector('.app-root');
                        if (appRoot && (!document.activeElement || document.activeElement === document.body)) {
                            appRoot.focus();
                        }
                    }

                    if (e.ctrlKey && (e.key === 'Tab' || e.key === 'Backtab' || e.code === 'Tab')) {
                        e.preventDefault();
                    }
                }, { capture: true });

                window.addEventListener('click', (e) => {
                    let active = document.activeElement;
                    let tag = active ? active.tagName : '';
                    let isInput = tag === 'INPUT' || tag === 'TEXTAREA';
                    if (!isInput && document.activeElement === document.body) {
                        let appRoot = document.querySelector('.app-root');
                        if (appRoot) appRoot.focus();
                    }
                });
            }
        "#;
        let _ = document::eval(script);
    });

    // Central application-wide keyboard command dispatcher
    let mut tree_clone = tree;

    let handle_keydown = move |evt: KeyboardEvent| {
        let key = evt.key();
        let code = evt.code();
        let modifiers = evt.modifiers();

        if let Some(cmd) = parse_key_command(&key, &code, &modifiers, false) {
            match cmd {
                AppCommand::SelectNextTab => {
                    evt.prevent_default();
                    tree_clone.write().select_next();
                }
                AppCommand::SelectPrevTab => {
                    evt.prevent_default();
                    tree_clone.write().select_prev();
                }
                AppCommand::NewTab => {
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
                AppCommand::NewContainer => {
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
                AppCommand::CloseActiveTab => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().remove_tab(id);
                    }
                }
                AppCommand::ToggleSidebar => {
                    let current = *sidebar_collapsed.read();
                    sidebar_collapsed.set(!current);
                }
                AppCommand::MoveTabUp => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().move_up(id);
                    }
                }
                AppCommand::MoveTabDown => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().move_down(id);
                    }
                }
                AppCommand::IncreaseIndent => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().increase_indent(id);
                    }
                }
                AppCommand::DecreaseIndent => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().decrease_indent(id);
                    }
                }
                AppCommand::CollapseActiveTab => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().set_collapsed(id, true);
                    }
                }
                AppCommand::ExpandActiveTab => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        tree_clone.write().set_collapsed(id, false);
                    }
                }
                AppCommand::RenameActiveTab => {
                    let active_id = tree_clone.read().active_tab_id;
                    if let Some(id) = active_id {
                        let title = tree_clone.read().get_node(id).map(|n| n.title.clone()).unwrap_or_default();
                        renaming_tab.set(Some((id, title)));
                    }
                }
                AppCommand::IncreaseFontSize => {
                    evt.prevent_default();
                    let current = *post_font_scale.read();
                    let next = ((current + 0.1).min(2.5) * 10.0).round() / 10.0;
                    post_font_scale.set(next);
                    settings.write().post_font_scale = next;
                }
                AppCommand::DecreaseFontSize => {
                    evt.prevent_default();
                    let current = *post_font_scale.read();
                    let next = ((current - 0.1).max(0.6) * 10.0).round() / 10.0;
                    post_font_scale.set(next);
                    settings.write().post_font_scale = next;
                }
                AppCommand::ResetFontSize => {
                    evt.prevent_default();
                    post_font_scale.set(1.0);
                    settings.write().post_font_scale = 1.0;
                }
                // Forward view commands to the command bus for active view consumption
                view_command => {
                    let active_id = tree_clone.read().active_tab_id;
                    let id = *next_cmd_id.peek();
                    *next_cmd_id.write() = id + 1;
                    command_bus.set(Some(CommandEvent::new(id, active_id, view_command)));
                }
            }
        }
    };

    rsx! {
        style { "{APP_STYLE}" }
        div {
            class: "app-root",
            style: "--post-font-scale: {post_font_scale};",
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
