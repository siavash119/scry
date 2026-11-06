use std::path::PathBuf;
use crate::model::api::client::{is_real_media_file, thread_archive_dir, thread_thumbnails_dir, ChanClient};
use crate::model::api::endpoint::{parse_target_url, ChanSite, ParsedTarget};
use crate::model::settings::AppSettings;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliArgs {
    pub command: Option<CliCommand>,
    pub config_file: Option<PathBuf>,
    pub directory: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliCommand {
    Download { target: String },
    Help,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadSummary {
    pub board: String,
    pub thread_no: u64,
    pub post_count: usize,
    pub thumbnails_downloaded: usize,
    pub originals_downloaded: usize,
    pub archive_dir: PathBuf,
}

impl CliArgs {
    /// Parses command line arguments.
    pub fn parse<I, T>(args: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = T>,
        T: Into<String>,
    {
        let raw_args: Vec<String> = args.into_iter().map(Into::into).collect();
        // If first argument is the program name/binary path, skip it
        let slice = if !raw_args.is_empty() && (raw_args[0].ends_with("rschan") || raw_args[0].contains('/')) {
            &raw_args[1..]
        } else {
            &raw_args[..]
        };

        let mut config_file = None;
        let mut directory = None;
        let mut command = None;
        let mut positional = Vec::new();

        let mut iter = slice.iter();
        while let Some(arg) = iter.next() {
            if arg == "-h" || arg == "--help" || arg == "help" {
                return Ok(CliArgs {
                    command: Some(CliCommand::Help),
                    config_file,
                    directory,
                });
            } else if arg == "-c" || arg == "--config" {
                if let Some(val) = iter.next() {
                    config_file = Some(PathBuf::from(val));
                } else {
                    return Err("Missing value for --config argument".to_string());
                }
            } else if let Some(val) = arg.strip_prefix("--config=") {
                config_file = Some(PathBuf::from(val));
            } else if arg == "-d" || arg == "--directory" {
                if let Some(val) = iter.next() {
                    directory = Some(PathBuf::from(val));
                } else {
                    return Err("Missing value for --directory argument".to_string());
                }
            } else if let Some(val) = arg.strip_prefix("--directory=") {
                directory = Some(PathBuf::from(val));
            } else {
                positional.push(arg.clone());
            }
        }

        if !positional.is_empty() {
            if positional[0] == "download" {
                if positional.len() > 1 {
                    command = Some(CliCommand::Download {
                        target: positional[1].clone(),
                    });
                } else {
                    return Err("Missing thread target for 'download' command. Example: ./rschan download https://boards.4chan.org/g/thread/110203754".to_string());
                }
            } else {
                return Err(format!("Unknown command '{}'. Supported commands: 'download', '--help'", positional[0]));
            }
        }

        Ok(CliArgs {
            command,
            config_file,
            directory,
        })
    }
}

pub fn print_help() {
    println!(
        r#"rschan - High-performance desktop imageboard client & archiver

USAGE:
    rschan [OPTIONS]
    rschan download <TARGET> [OPTIONS]

COMMANDS:
    download <TARGET>    Download a thread, all its thumbnails, and all original media
                         into the local archive. TARGET can be a full 4chan URL or shorthand:
                           - https://boards.4chan.org/g/thread/110203754
                           - /g/110203754 or g/110203754
                           - /g/thread/110203754
    help, -h, --help     Print this help message

OPTIONS:
    -c, --config <FILE>       Load settings from a specific config file instead of default
    -d, --directory <DIR>     Override the local archive storage directory
"#
    );
}

/// Executes the CLI download command for the specified target.
pub async fn run_cli_download(args: CliArgs) -> Result<DownloadSummary, String> {
    let target = match args.command {
        Some(CliCommand::Download { target }) => target,
        Some(CliCommand::Help) => {
            print_help();
            return Err("Help displayed".to_string());
        }
        None => return Err("No command specified".to_string()),
    };

    // 1. Resolve configuration
    let mut settings = if let Some(ref config_path) = args.config_file {
        AppSettings::load_from(config_path)
            .ok_or_else(|| format!("Failed to load configuration from {}", config_path.display()))?
    } else {
        AppSettings::load_or_default()
    };

    // 2. Override directory if specified
    if let Some(dir) = args.directory {
        settings.storage_directory = dir;
    }

    let storage_dir = settings.storage_directory.clone();
    std::fs::create_dir_all(&storage_dir)
        .map_err(|e| format!("Failed to create storage directory {}: {}", storage_dir.display(), e))?;

    // 3. Parse target destination
    let parsed = parse_target_url(&target).ok_or_else(|| {
        format!(
            "Invalid target '{}'. Specify a URL like 'https://boards.4chan.org/g/thread/110203754' or shorthand like 'g/110203754'.",
            target
        )
    })?;

    let (board_code, thread_no) = match parsed {
        ParsedTarget::Thread { board_code, thread_no } => (board_code, thread_no),
        ParsedTarget::Catalog { board_code } => {
            return Err(format!(
                "Target '/{}/catalog' is a catalog. Please specify a specific thread to download (e.g. '/{}/<thread_no>').",
                board_code, board_code
            ));
        }
        ParsedTarget::Board { board_code } => {
            return Err(format!(
                "Target '/{}/' is a board. Please specify a specific thread to download (e.g. '/{}/<thread_no>').",
                board_code, board_code
            ));
        }
    };

    let clean_board = board_code.trim_matches('/').to_lowercase();
    tracing::info!(
        board = %clean_board,
        thread_no,
        storage_dir = %storage_dir.display(),
        "starting thread download"
    );

    // 4. Fetch thread JSON and archive it
    tracing::info!("fetching thread metadata");
    let client = ChanClient::new(ChanSite::four_chan());
    let thread = client
        .fetch_thread(&clean_board, thread_no, Some(&storage_dir))
        .await
        .map_err(|e| format!("Failed to fetch thread /{}/{}: {}", clean_board, thread_no, e))?;

    let op_time = thread.op().map(|op| op.time).unwrap_or(0);
    let thread_dir = thread_archive_dir(&storage_dir, &clean_board, op_time, thread_no);
    let thumb_dir = thread_thumbnails_dir(&storage_dir, &clean_board, op_time, thread_no);
    let _ = std::fs::create_dir_all(&thread_dir);
    let _ = std::fs::create_dir_all(&thumb_dir);

    let media_posts: Vec<_> = thread.posts.iter().filter(|p| p.has_file()).collect();
    tracing::info!(
        board = %clean_board,
        thread_no,
        posts = thread.posts.len(),
        media_files = media_posts.len(),
        "thread metadata loaded"
    );

    // 5. Download Thumbnails & Flags
    let mut thumbnails_downloaded = 0;
    if !media_posts.is_empty() {
        tracing::info!(count = media_posts.len(), "downloading thumbnails");
        for post in &media_posts {
            let tim = post.tim.unwrap_or(post.no);
            let thumb_filename = format!("{}s.jpg", tim);
            let thumb_url = format!("https://i.4cdn.org/{}/{}", clean_board, thumb_filename);

            match client
                .download_and_save_thumbnail(&clean_board, thread_no, &thumb_url, &thumb_filename, &storage_dir)
                .await
            {
                Ok(_) => thumbnails_downloaded += 1,
                Err(e) => tracing::warn!(file = %thumb_filename, error = %e, "failed downloading thumbnail"),
            }

            if let Some(ref code) = post.country {
                let _ = client.download_and_save_flag(code, &storage_dir).await;
            }
        }
        tracing::info!(downloaded = thumbnails_downloaded, "downloaded thumbnails");
    }

    // 6. Download Original Media
    let mut originals_downloaded = 0;
    if !media_posts.is_empty() {
        tracing::info!(count = media_posts.len(), "downloading original media");
        for (i, post) in media_posts.iter().enumerate() {
            let tim = post.tim.unwrap_or(post.no);
            let ext = post.ext.as_deref().unwrap_or(".jpg");
            let clean_ext = if ext.starts_with('.') {
                ext.to_string()
            } else {
                format!(".{}", ext)
            };
            let filename = format!("{}{}", tim, clean_ext);
            let remote_url = format!("https://i.4cdn.org/{}/{}", clean_board, filename);
            let dest = thread_dir.join(&filename);

            if dest.exists() && is_real_media_file(&dest) {
                tracing::debug!(
                    index = i + 1,
                    total = media_posts.len(),
                    file = %filename,
                    "original media already archived"
                );
                originals_downloaded += 1;
                continue;
            }

            match client
                .download_and_save_original(&clean_board, thread_no, &remote_url, &filename, &storage_dir)
                .await
            {
                Ok(_) => {
                    tracing::info!(
                        index = i + 1,
                        total = media_posts.len(),
                        file = %filename,
                        "downloaded original media file"
                    );
                    originals_downloaded += 1;
                }
                Err(e) => {
                    tracing::error!(
                        index = i + 1,
                        total = media_posts.len(),
                        file = %filename,
                        error = %e,
                        "failed downloading original media file"
                    );
                }
            }
        }
        tracing::info!(
            downloaded = originals_downloaded,
            total = media_posts.len(),
            "downloaded original media files"
        );
    }

    Ok(DownloadSummary {
        board: clean_board,
        thread_no,
        post_count: thread.posts.len(),
        thumbnails_downloaded,
        originals_downloaded,
        archive_dir: thread_dir,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_cli_download_command_url() {
        let args = vec![
            "./rschan".to_string(),
            "download".to_string(),
            "https://boards.4chan.org/g/thread/110203754".to_string(),
        ];
        let parsed = CliArgs::parse(args).unwrap();
        assert_eq!(
            parsed,
            CliArgs {
                command: Some(CliCommand::Download {
                    target: "https://boards.4chan.org/g/thread/110203754".to_string(),
                }),
                config_file: None,
                directory: None,
            }
        );
    }

    #[test]
    fn test_parse_cli_download_command_shorthands() {
        let args = vec![
            "rschan".to_string(),
            "download".to_string(),
            "/g/110203754".to_string(),
        ];
        let parsed = CliArgs::parse(args).unwrap();
        assert_eq!(
            parsed.command,
            Some(CliCommand::Download {
                target: "/g/110203754".to_string(),
            })
        );

        let args2 = vec![
            "rschan".to_string(),
            "download".to_string(),
            "g/thread/110203754".to_string(),
        ];
        let parsed2 = CliArgs::parse(args2).unwrap();
        assert_eq!(
            parsed2.command,
            Some(CliCommand::Download {
                target: "g/thread/110203754".to_string(),
            })
        );
    }

    #[test]
    fn test_parse_cli_config_and_directory_flags() {
        // Flag before command
        let args = vec![
            "rschan".to_string(),
            "-c".to_string(),
            "/tmp/my_settings.json".to_string(),
            "-d".to_string(),
            "/tmp/custom_archives".to_string(),
            "download".to_string(),
            "https://boards.4chan.org/g/thread/110203754".to_string(),
        ];
        let parsed = CliArgs::parse(args).unwrap();
        assert_eq!(parsed.config_file, Some(PathBuf::from("/tmp/my_settings.json")));
        assert_eq!(parsed.directory, Some(PathBuf::from("/tmp/custom_archives")));
        assert_eq!(
            parsed.command,
            Some(CliCommand::Download {
                target: "https://boards.4chan.org/g/thread/110203754".to_string(),
            })
        );

        // Long form with equals
        let args2 = vec![
            "rschan".to_string(),
            "download".to_string(),
            "--config=/etc/rschan.json".to_string(),
            "--directory=/var/data/rschan".to_string(),
            "g/110203754".to_string(),
        ];
        let parsed2 = CliArgs::parse(args2).unwrap();
        assert_eq!(parsed2.config_file, Some(PathBuf::from("/etc/rschan.json")));
        assert_eq!(parsed2.directory, Some(PathBuf::from("/var/data/rschan")));
        assert_eq!(
            parsed2.command,
            Some(CliCommand::Download {
                target: "g/110203754".to_string(),
            })
        );
    }

    #[test]
    fn test_parse_cli_help_flag() {
        let args = vec!["rschan".to_string(), "--help".to_string()];
        let parsed = CliArgs::parse(args).unwrap();
        assert_eq!(parsed.command, Some(CliCommand::Help));

        let args2 = vec!["rschan".to_string(), "-h".to_string()];
        let parsed2 = CliArgs::parse(args2).unwrap();
        assert_eq!(parsed2.command, Some(CliCommand::Help));
    }

    #[test]
    fn test_parse_cli_no_args_launches_gui() {
        let args = vec!["./rschan".to_string()];
        let parsed = CliArgs::parse(args).unwrap();
        assert_eq!(parsed.command, None);
    }

    #[test]
    fn test_parse_cli_missing_args_errors() {
        let args = vec!["rschan".to_string(), "download".to_string()];
        assert!(CliArgs::parse(args).is_err());

        let args_c = vec!["rschan".to_string(), "-c".to_string()];
        assert!(CliArgs::parse(args_c).is_err());

        let args_d = vec!["rschan".to_string(), "-d".to_string()];
        assert!(CliArgs::parse(args_d).is_err());
    }

    #[tokio::test]
    async fn test_run_cli_download_end_to_end() {
        let temp_dir = std::env::temp_dir().join(format!("rschan_cli_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&temp_dir);

        let args = CliArgs {
            command: Some(CliCommand::Download {
                target: "https://boards.4chan.org/g/thread/100000000".to_string(),
            }),
            config_file: None,
            directory: Some(temp_dir.clone()),
        };

        let summary = run_cli_download(args).await.unwrap();
        assert_eq!(summary.board, "g");
        assert_eq!(summary.thread_no, 100000000);
        assert!(summary.post_count > 0);

        // Verify folder and file structure:
        let ym = crate::model::api::client::year_month_from_timestamp(1729324800);
        // 1. Thread JSON: {temp_dir}/g/{YYYY-MM}/100000000/thread.json
        let thread_json = temp_dir.join("g").join(&ym).join("100000000").join("thread.json");
        assert!(thread_json.exists(), "thread.json must exist at expected location");

        // 2. Thumbnails dir: {temp_dir}/g/{YYYY-MM}/100000000/thumbnails/
        let thumb_dir = temp_dir.join("g").join(&ym).join("100000000").join("thumbnails");
        assert!(thumb_dir.exists(), "thumbnails directory must exist at expected location");

        // Clean up
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[tokio::test]
    async fn test_run_cli_download_with_custom_config_file() {
        let temp_dir = std::env::temp_dir().join(format!("rschan_cli_cfg_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&temp_dir);

        let custom_archive_dir = temp_dir.join("archive_store");
        let config_file = temp_dir.join("settings.json");

        let settings = AppSettings {
            storage_directory: custom_archive_dir.clone(),
            ..Default::default()
        };
        settings.save_to(&config_file).unwrap();

        let args = CliArgs {
            command: Some(CliCommand::Download {
                target: "/g/100000000".to_string(),
            }),
            config_file: Some(config_file),
            directory: None, // Will use custom_archive_dir from config_file
        };

        let summary = run_cli_download(args).await.unwrap();
        let ym = crate::model::api::client::year_month_from_timestamp(1729324800);
        assert_eq!(summary.archive_dir, custom_archive_dir.join("g").join(&ym).join("100000000"));
        assert!(custom_archive_dir.join("g").join(&ym).join("100000000").join("thread.json").exists());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[tokio::test]
    async fn test_run_cli_download_rejects_board_target() {
        let args = CliArgs {
            command: Some(CliCommand::Download {
                target: "/g/".to_string(),
            }),
            config_file: None,
            directory: None,
        };

        let err = run_cli_download(args).await.unwrap_err();
        assert!(err.contains("Target '/g/' is a board"));
    }
}

