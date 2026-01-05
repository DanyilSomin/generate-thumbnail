use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tempfile::{Builder, TempDir, TempPath};

use crate::tools::{CommandError, ToolRunner, Toolset};

#[derive(Clone, Debug)]
pub struct Config {
    pub input_path: PathBuf,
    pub output_path: PathBuf,
    pub size: u32,
    pub timeout: Duration,
    pub page: u32,
    pub verbose: bool,
}

#[derive(Debug)]
pub struct AppError {
    message: String,
}

impl AppError {
    fn new(message: impl Into<String>) -> Self {
        AppError {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for AppError {}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        AppError::new(err.to_string())
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Route {
    Raster,
    Svg,
    Pdf,
    Video,
    Audio,
    Office,
    Text,
    Archive,
    Sqlite,
    Cert,
}

pub async fn generate_thumbnail(config: &Config, tools: &Toolset) -> Result<(), AppError> {
    let temp_dir = TempDir::new()?;
    let runner = ToolRunner::new(tools, config.timeout, config.verbose);

    let extension = detect_extension(&config.input_path);
    let mime = detect_mime(&runner, &config.input_path).await;

    let route = route_from_extension(extension.as_deref())
        .or_else(|| route_from_mime(mime.as_deref()));

    let handler_output = match route {
        Some(Route::Raster) => {
            log_handler(config, "raster");
            handle_raster(&runner, config, temp_dir.path()).await
        }
        Some(Route::Svg) => {
            log_handler(config, "svg");
            handle_svg(&runner, config, temp_dir.path()).await
        }
        Some(Route::Pdf) => {
            log_handler(config, "pdf");
            handle_pdf(&runner, config, temp_dir.path()).await
        }
        Some(Route::Video) => {
            log_handler(config, "video");
            handle_video(&runner, config, temp_dir.path()).await
        }
        Some(Route::Audio) => {
            log_handler(config, "audio");
            handle_audio(&runner, config, temp_dir.path()).await
        }
        Some(Route::Office) => {
            log_handler(config, "office");
            handle_office(&runner, config, temp_dir.path()).await
        }
        Some(Route::Text) => {
            log_handler(config, "text");
            handle_text(&runner, config, temp_dir.path()).await
        }
        Some(Route::Archive) => {
            log_handler(config, "archive");
            handle_archive(&runner, config, temp_dir.path()).await
        }
        Some(Route::Sqlite) => {
            log_handler(config, "sqlite");
            handle_sqlite(&runner, config, temp_dir.path()).await
        }
        Some(Route::Cert) => {
            log_handler(config, "cert");
            handle_cert(&runner, config, temp_dir.path()).await
        }
        None => None,
    };

    let handler_output = match handler_output {
        Some(path) => path,
        None => {
            log_handler(config, "generic");
            generic_thumbnail(
                &runner,
                config,
                temp_dir.path(),
                extension.as_deref(),
                mime.as_deref(),
                None,
            )
            .await?
        }
    };

    let temp_output = prepare_output_temp(&config.output_path)?;
    normalize_png(&runner, config.size, &handler_output, &temp_output).await?;
    persist_output(temp_output, &config.output_path)?;

    Ok(())
}

fn log_handler(config: &Config, name: &str) {
    if config.verbose {
        eprintln!("handler: {name}");
    }
}

fn log_tool_error(config: &Config, tool: &str, err: &CommandError) {
    if !config.verbose {
        return;
    }
    match err {
        CommandError::NotFound => eprintln!("tool missing: {tool}"),
        CommandError::Timeout(cmd) => eprintln!("tool timeout: {tool} ({cmd})"),
        CommandError::Failed(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let summary = stderr.lines().next().unwrap_or("");
            if summary.is_empty() {
                eprintln!("tool failed: {tool}");
            } else {
                eprintln!("tool failed: {tool} ({summary})");
            }
        }
        CommandError::Io(err) => eprintln!("tool io error: {tool} ({err})"),
    }
}

fn detect_extension(path: &Path) -> Option<String> {
    let file_name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
    for ext in MULTI_EXTS {
        let suffix = format!(".{ext}");
        if file_name.ends_with(&suffix) {
            return Some(ext.to_string());
        }
    }
    path.extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
}

async fn detect_mime(runner: &ToolRunner<'_>, path: &Path) -> Option<String> {
    match runner.file_mime(path).await {
        Ok(mime) if !mime.is_empty() => Some(mime),
        _ => None,
    }
}

fn route_from_extension(ext: Option<&str>) -> Option<Route> {
    let ext = ext?;
    if in_list(ext, RASTER_EXTS) {
        Some(Route::Raster)
    } else if in_list(ext, VECTOR_EXTS) {
        Some(Route::Svg)
    } else if in_list(ext, PDF_EXTS) {
        Some(Route::Pdf)
    } else if in_list(ext, VIDEO_EXTS) {
        Some(Route::Video)
    } else if in_list(ext, AUDIO_EXTS) {
        Some(Route::Audio)
    } else if in_list(ext, OFFICE_EXTS) {
        Some(Route::Office)
    } else if in_list(ext, TEXT_EXTS) {
        Some(Route::Text)
    } else if in_list(ext, ARCHIVE_EXTS) {
        Some(Route::Archive)
    } else if in_list(ext, SQLITE_EXTS) {
        Some(Route::Sqlite)
    } else if in_list(ext, CERT_EXTS) {
        Some(Route::Cert)
    } else {
        None
    }
}

fn route_from_mime(mime: Option<&str>) -> Option<Route> {
    let mime = mime?;
    if mime == "image/svg+xml" {
        Some(Route::Svg)
    } else if mime.starts_with("image/") {
        Some(Route::Raster)
    } else if mime == "application/pdf" {
        Some(Route::Pdf)
    } else if mime.starts_with("video/") {
        Some(Route::Video)
    } else if mime.starts_with("audio/") {
        Some(Route::Audio)
    } else if mime.starts_with("text/") {
        Some(Route::Text)
    } else if mime == "application/json" || mime.ends_with("+json") {
        Some(Route::Text)
    } else if mime == "application/xml" || mime.ends_with("+xml") {
        Some(Route::Text)
    } else if mime == "application/zip"
        || mime == "application/x-tar"
        || mime == "application/x-7z-compressed"
        || mime == "application/x-rar"
    {
        Some(Route::Archive)
    } else if mime == "application/vnd.sqlite3" || mime == "application/x-sqlite3" {
        Some(Route::Sqlite)
    } else if mime == "application/x-pkcs12" {
        Some(Route::Cert)
    } else {
        None
    }
}

fn in_list(ext: &str, list: &[&str]) -> bool {
    list.iter().any(|e| e == &ext)
}

async fn handle_raster(
    runner: &ToolRunner<'_>,
    config: &Config,
    temp_dir: &Path,
) -> Option<PathBuf> {
    let output = temp_png_path(temp_dir, "raster").ok()?;
    match runner.vipsthumbnail(&config.input_path, config.size, &output).await {
        Ok(()) => return Some(output),
        Err(err) => log_tool_error(config, "vipsthumbnail", &err),
    }

    let output = temp_png_path(temp_dir, "raster").ok()?;
    match runner.magick_thumbnail(&config.input_path, config.size, &output).await {
        Ok(()) => Some(output),
        Err(err) => {
            log_tool_error(config, "magick", &err);
            None
        }
    }
}

async fn handle_svg(
    runner: &ToolRunner<'_>,
    config: &Config,
    temp_dir: &Path,
) -> Option<PathBuf> {
    let output = temp_png_path(temp_dir, "svg").ok()?;
    match runner
        .rsvg_convert(&config.input_path, config.size, &output)
        .await
    {
        Ok(()) => Some(output),
        Err(err) => {
            log_tool_error(config, "rsvg-convert", &err);
            None
        }
    }
}

async fn handle_pdf(
    runner: &ToolRunner<'_>,
    config: &Config,
    temp_dir: &Path,
) -> Option<PathBuf> {
    let base = temp_base_path(temp_dir, "pdfpage").ok()?;
    match runner
        .pdftoppm(&config.input_path, config.size, config.page, &base)
        .await
    {
        Ok(path) => return Some(path),
        Err(err) => log_tool_error(config, "pdftoppm", &err),
    }

    let output = temp_png_path(temp_dir, "pdfpage").ok()?;
    match runner
        .mutool_draw(&config.input_path, config.size, config.page, &output)
        .await
    {
        Ok(()) => return Some(output),
        Err(err) => log_tool_error(config, "mutool", &err),
    }

    let output = temp_png_path(temp_dir, "pdfpage").ok()?;
    match runner
        .ghostscript_pdf(&config.input_path, config.page, &output)
        .await
    {
        Ok(()) => Some(output),
        Err(err) => {
            log_tool_error(config, "gs", &err);
            None
        }
    }
}

async fn handle_video(
    runner: &ToolRunner<'_>,
    config: &Config,
    temp_dir: &Path,
) -> Option<PathBuf> {
    let output = temp_png_path(temp_dir, "video").ok()?;
    match runner
        .ffmpeg_frame(&config.input_path, config.size, &output)
        .await
    {
        Ok(()) => Some(output),
        Err(err) => {
            log_tool_error(config, "ffmpeg", &err);
            None
        }
    }
}

async fn handle_audio(
    runner: &ToolRunner<'_>,
    config: &Config,
    temp_dir: &Path,
) -> Option<PathBuf> {
    let output = temp_png_path(temp_dir, "audio").ok()?;
    match runner.ffmpeg_cover(&config.input_path, &output).await {
        Ok(()) => {
            if is_png_file(&output) {
                return Some(output);
            }
        }
        Err(err) => log_tool_error(config, "ffmpeg", &err),
    }

    let output = temp_png_path(temp_dir, "audio").ok()?;
    match runner
        .ffmpeg_waveform(&config.input_path, config.size, &output)
        .await
    {
        Ok(()) => Some(output),
        Err(err) => {
            log_tool_error(config, "ffmpeg", &err);
            None
        }
    }
}

async fn handle_office(
    runner: &ToolRunner<'_>,
    config: &Config,
    temp_dir: &Path,
) -> Option<PathBuf> {
    let out_dir = temp_dir.join("office");
    if fs::create_dir_all(&out_dir).is_err() {
        return None;
    }

    if let Err(err) = runner
        .soffice_convert_pdf(&config.input_path, &out_dir, temp_dir)
        .await
    {
        log_tool_error(config, "soffice", &err);
        return None;
    }

    let pdf = newest_pdf(&out_dir)?;
    let pdf_config = Config {
        input_path: pdf,
        output_path: config.output_path.clone(),
        size: config.size,
        timeout: config.timeout,
        page: config.page,
        verbose: config.verbose,
    };

    handle_pdf(runner, &pdf_config, temp_dir).await
}

async fn handle_text(
    runner: &ToolRunner<'_>,
    config: &Config,
    temp_dir: &Path,
) -> Option<PathBuf> {
    let content_path = if is_markup_ext(
        detect_extension(&config.input_path)
            .as_deref()
            .unwrap_or(""),
    ) && runner.tool_path("pandoc").is_ok()
    {
        let out = temp_txt_path(temp_dir, "markup").ok()?;
        if let Err(err) = runner.pandoc_to_plain(&config.input_path, &out).await {
            log_tool_error(config, "pandoc", &err);
            return None;
        }
        out
    } else {
        config.input_path.clone()
    };

    let snippet = read_snippet(&content_path).ok()?;
    let header = format!(
        "{}  ({})\n{}\n",
        file_basename(&config.input_path),
        display_ext(detect_extension(&config.input_path).as_deref()),
        "-".repeat(40)
    );

    let rendered_text = format!("{header}{snippet}");
    let text_file = write_temp_text(temp_dir, "snippet", &rendered_text).ok()?;
    let output = temp_png_path(temp_dir, "text").ok()?;

    match runner
        .pango_view(
            text_file.as_ref(),
            "Monospace 10",
            config.size.saturating_mul(2),
            12,
            &output,
        )
        .await
    {
        Ok(()) => Some(output),
        Err(err) => {
            log_tool_error(config, "pango-view", &err);
            None
        }
    }
}

async fn handle_archive(
    runner: &ToolRunner<'_>,
    config: &Config,
    temp_dir: &Path,
) -> Option<PathBuf> {
    let listing = match runner.bsdtar_list(&config.input_path).await {
        Ok(text) => text,
        Err(err) => {
            log_tool_error(config, "bsdtar", &err);
            match runner.sevenz_list(&config.input_path).await {
                Ok(text) => text,
                Err(err) => {
                    log_tool_error(config, "7z", &err);
                    return None;
                }
            }
        }
    };

    let snippet = first_lines(&listing, 80);
    let header = format!(
        "{}  ({})\n{}\n",
        file_basename(&config.input_path),
        display_ext(detect_extension(&config.input_path).as_deref()),
        "-".repeat(40)
    );

    let rendered_text = format!("{header}{snippet}");
    let text_file = write_temp_text(temp_dir, "archive", &rendered_text).ok()?;
    let output = temp_png_path(temp_dir, "archive").ok()?;

    match runner
        .pango_view(
            text_file.as_ref(),
            "Monospace 10",
            config.size.saturating_mul(2),
            12,
            &output,
        )
        .await
    {
        Ok(()) => Some(output),
        Err(err) => {
            log_tool_error(config, "pango-view", &err);
            None
        }
    }
}

async fn handle_sqlite(
    runner: &ToolRunner<'_>,
    config: &Config,
    temp_dir: &Path,
) -> Option<PathBuf> {
    let tables = match runner.sqlite_tables(&config.input_path).await {
        Ok(text) => text,
        Err(err) => {
            log_tool_error(config, "sqlite3", &err);
            return None;
        }
    };
    let schema = match runner.sqlite_schema(&config.input_path).await {
        Ok(text) => text,
        Err(err) => {
            log_tool_error(config, "sqlite3", &err);
            return None;
        }
    };

    let header = format!(
        "{}  ({})\n{}\n",
        file_basename(&config.input_path),
        display_ext(detect_extension(&config.input_path).as_deref()),
        "-".repeat(40)
    );

    let body = format!("TABLES:\n{tables}\nSCHEMA:\n{schema}");
    let rendered_text = format!("{header}{body}");
    let text_file = write_temp_text(temp_dir, "sqlite", &rendered_text).ok()?;
    let output = temp_png_path(temp_dir, "sqlite").ok()?;

    match runner
        .pango_view(
            text_file.as_ref(),
            "Monospace 10",
            config.size.saturating_mul(2),
            12,
            &output,
        )
        .await
    {
        Ok(()) => Some(output),
        Err(err) => {
            log_tool_error(config, "pango-view", &err);
            None
        }
    }
}

async fn handle_cert(
    runner: &ToolRunner<'_>,
    config: &Config,
    temp_dir: &Path,
) -> Option<PathBuf> {
    let ext = detect_extension(&config.input_path);
    let output_text = if matches!(ext.as_deref(), Some("p12") | Some("pfx")) {
        match runner.openssl_pkcs12(&config.input_path).await {
            Ok(text) => text,
            Err(err) => {
                log_tool_error(config, "openssl", &err);
                let note = "P12/PFX password required";
                return match generic_thumbnail(
                    runner,
                    config,
                    temp_dir,
                    ext.as_deref(),
                    None,
                    Some(note),
                )
                .await
                {
                    Ok(path) => Some(path),
                    Err(_) => None,
                };
            }
        }
    } else {
        match runner.openssl_x509(&config.input_path).await {
            Ok(text) => text,
            Err(err) => {
                log_tool_error(config, "openssl", &err);
                return None;
            }
        }
    };

    let header = format!(
        "{}  ({})\n{}\n",
        file_basename(&config.input_path),
        display_ext(ext.as_deref()),
        "-".repeat(40)
    );

    let rendered_text = format!("{header}{output_text}");
    let text_file = write_temp_text(temp_dir, "cert", &rendered_text).ok()?;
    let output = temp_png_path(temp_dir, "cert").ok()?;

    match runner
        .pango_view(
            text_file.as_ref(),
            "Monospace 10",
            config.size.saturating_mul(2),
            12,
            &output,
        )
        .await
    {
        Ok(()) => Some(output),
        Err(err) => {
            log_tool_error(config, "pango-view", &err);
            None
        }
    }
}

async fn generic_thumbnail(
    runner: &ToolRunner<'_>,
    config: &Config,
    temp_dir: &Path,
    ext: Option<&str>,
    mime: Option<&str>,
    note: Option<&str>,
) -> Result<PathBuf, AppError> {
    let metadata = fs::metadata(&config.input_path).ok();
    let size_bytes = metadata.map(|m| m.len()).unwrap_or(0);
    let ext_display = display_ext(ext);
    let name = file_basename(&config.input_path);
    let mime_display = mime.unwrap_or("unknown");

    let mut content = format!(
        "EXT: {ext_display}\nNAME: {name}\nMIME: {mime_display}\nSIZE: {size_bytes} bytes\n"
    );
    if let Some(note) = note {
        content.push_str(&format!("NOTE: {note}\n"));
    }

    let text_file = write_temp_text(temp_dir, "generic", &content)?;
    let output = temp_png_path(temp_dir, "generic")?;

    match runner
        .pango_view(
            text_file.as_ref(),
            "Sans 14",
            config.size.saturating_mul(2),
            18,
            &output,
        )
        .await
    {
        Ok(()) => Ok(output),
        Err(err) => {
            log_tool_error(config, "pango-view", &err);
            let label = ext_display;
            match runner.magick_label(&label, config.size, &output).await {
                Ok(()) => Ok(output),
                Err(err) => {
                    log_tool_error(config, "magick", &err);
                    write_placeholder_png(&output)?;
                    Ok(output)
                }
            }
        }
    }
}

async fn normalize_png(
    runner: &ToolRunner<'_>,
    size: u32,
    input: &Path,
    output: &Path,
) -> Result<(), AppError> {
    if let Ok(()) = runner.vipsthumbnail(input, size, output).await {
        return Ok(());
    }
    if let Ok(()) = runner.magick_thumbnail(input, size, output).await {
        return Ok(());
    }
    fs::copy(input, output)?;
    Ok(())
}

fn prepare_output_temp(output_path: &Path) -> Result<TempPath, AppError> {
    let parent = output_path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let temp = Builder::new()
        .prefix(".thumb-")
        .suffix(".png")
        .tempfile_in(parent)?;
    let path = temp.into_temp_path();
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    Ok(path)
}

fn persist_output(temp_path: TempPath, output_path: &Path) -> Result<(), AppError> {
    temp_path
        .persist(output_path)
        .map(|_| ())
        .map_err(|err| AppError::new(err.to_string()))
}

fn temp_png_path(dir: &Path, prefix: &str) -> Result<PathBuf, AppError> {
    let temp = Builder::new().prefix(prefix).suffix(".png").tempfile_in(dir)?;
    let path = temp.path().to_path_buf();
    drop(temp);
    Ok(path)
}

fn temp_base_path(dir: &Path, prefix: &str) -> Result<PathBuf, AppError> {
    let temp = Builder::new().prefix(prefix).tempfile_in(dir)?;
    let path = temp.path().to_path_buf();
    drop(temp);
    Ok(path)
}

fn temp_txt_path(dir: &Path, prefix: &str) -> Result<PathBuf, AppError> {
    let temp = Builder::new().prefix(prefix).suffix(".txt").tempfile_in(dir)?;
    let path = temp.path().to_path_buf();
    drop(temp);
    Ok(path)
}

fn write_temp_text(dir: &Path, prefix: &str, text: &str) -> Result<TempPath, AppError> {
    let file = Builder::new()
        .prefix(prefix)
        .suffix(".txt")
        .tempfile_in(dir)?;
    fs::write(file.path(), text)?;
    Ok(file.into_temp_path())
}



fn read_snippet(path: &Path) -> Result<String, AppError> {
    let file = fs::File::open(path)?;
    let mut buffer = Vec::new();
    let mut handle = file.take(16_u64 * 1024);
    handle.read_to_end(&mut buffer)?;
    let text = String::from_utf8_lossy(&buffer);
    let lines: Vec<&str> = text.lines().take(80).collect();
    Ok(lines.join("\n"))
}

fn first_lines(text: &str, limit: usize) -> String {
    text.lines().take(limit).collect::<Vec<_>>().join("\n")
}

fn is_png_file(path: &Path) -> bool {
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(_) => return false,
    };
    let mut header = [0u8; 8];
    if file.read_exact(&mut header).is_err() {
        return false;
    }
    header == [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
}

fn file_basename(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "(unknown)".to_string())
}

fn display_ext(ext: Option<&str>) -> String {
    ext.map(|e| e.to_ascii_uppercase()).unwrap_or_else(|| "FILE".to_string())
}

fn is_markup_ext(ext: &str) -> bool {
    in_list(ext, MARKUP_EXTS)
}

fn newest_pdf(dir: &Path) -> Option<PathBuf> {
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("pdf"))
            != Some(true)
        {
            continue;
        }
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        let modified = match metadata.modified() {
            Ok(modified) => modified,
            Err(_) => continue,
        };
        match &newest {
            Some((time, _)) if modified <= *time => {}
            _ => newest = Some((modified, path)),
        }
    }
    newest.map(|(_, path)| path)
}

fn write_placeholder_png(path: &Path) -> Result<(), AppError> {
    fs::write(path, PLACEHOLDER_PNG)?;
    Ok(())
}

const PLACEHOLDER_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49,
    0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06,
    0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44,
    0x41, 0x54, 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d,
    0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42,
    0x60, 0x82,
];

const MULTI_EXTS: &[&str] = &["tar.gz", "tar.bz2", "tar.xz", "tar.zst"];

const RASTER_EXTS: &[&str] = &[
    "jpg", "jpeg", "jpe", "png", "apng", "gif", "webp", "bmp", "tif", "tiff", "avif",
    "heic", "heif", "ico", "tga", "ppm", "pgm", "pbm", "pnm", "pam", "hdr", "exr",
];

const VECTOR_EXTS: &[&str] = &["svg", "svgz"];
const PDF_EXTS: &[&str] = &["pdf"];

const VIDEO_EXTS: &[&str] = &[
    "mp4", "m4v", "mkv", "mov", "avi", "webm", "flv", "wmv", "mpg", "mpeg", "m2v",
    "m2ts", "mts", "ts", "3gp", "3g2", "ogv", "vob",
];

const AUDIO_EXTS: &[&str] = &[
    "mp3", "m4a", "aac", "wav", "flac", "ogg", "opus", "wma", "aiff", "aif", "aifc",
    "alac", "amr", "mid", "midi",
];

const OFFICE_EXTS: &[&str] = &[
    "doc", "dot", "docx", "dotx", "docm", "dotm", "rtf", "odt", "ott", "sxw", "xls",
    "xlt", "xlsx", "xltx", "xlsm", "xltm", "ods", "ots", "sxc", "ppt", "pot", "pptx",
    "potx", "pptm", "potm", "odp", "otp", "sxi",
];

const TEXT_EXTS: &[&str] = &[
    "txt", "log", "conf", "cfg", "ini", "env", "properties", "md", "markdown", "rst",
    "adoc", "tex", "csv", "tsv", "json", "jsonc", "xml", "xsd", "xslt", "yaml", "yml",
    "toml", "ron", "proto", "c", "cc", "cpp", "cxx", "h", "hh", "hpp", "hxx", "rs",
    "py", "pyi", "js", "mjs", "cjs", "ts", "tsx", "jsx", "go", "java", "kt", "kts",
    "swift", "rb", "php", "pl", "pm", "lua", "sh", "bash", "zsh", "fish", "ps1", "sql",
    "css", "scss", "less", "nix", "dockerfile", "makefile", "cmake", "gradle",
];

const MARKUP_EXTS: &[&str] = &["md", "markdown", "rst", "adoc", "tex"];

const ARCHIVE_EXTS: &[&str] = &[
    "zip", "tar", "tgz", "tar.gz", "tbz", "tbz2", "tar.bz2", "txz", "tar.xz", "tar.zst",
    "cpio", "ar", "deb", "7z", "rar", "iso", "gz", "bz2", "xz", "zst",
];

const SQLITE_EXTS: &[&str] = &["sqlite", "sqlite3", "db"];
const CERT_EXTS: &[&str] = &["pem", "crt", "cer", "p12", "pfx"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_by_extension() {
        assert_eq!(route_from_extension(Some("png")), Some(Route::Raster));
        assert_eq!(route_from_extension(Some("svg")), Some(Route::Svg));
        assert_eq!(route_from_extension(Some("pdf")), Some(Route::Pdf));
        assert_eq!(route_from_extension(Some("mp4")), Some(Route::Video));
        assert_eq!(route_from_extension(Some("mp3")), Some(Route::Audio));
        assert_eq!(route_from_extension(Some("docx")), Some(Route::Office));
        assert_eq!(route_from_extension(Some("md")), Some(Route::Text));
        assert_eq!(route_from_extension(Some("zip")), Some(Route::Archive));
        assert_eq!(route_from_extension(Some("sqlite")), Some(Route::Sqlite));
        assert_eq!(route_from_extension(Some("pem")), Some(Route::Cert));
    }

    #[tokio::test]
    async fn generic_when_tools_missing() {
        let temp_dir = TempDir::new().unwrap();
        let input_path = temp_dir.path().join("input.png");
        fs::write(&input_path, b"not a real png").unwrap();

        let output_path = temp_dir.path().join("output.png");
        let config = Config {
            input_path,
            output_path: output_path.clone(),
            size: 320,
            timeout: Duration::from_secs(1),
            page: 1,
            verbose: false,
        };

        let tools = Toolset::empty();
        generate_thumbnail(&config, &tools).await.unwrap();

        let output = fs::read(&output_path).unwrap();
        assert!(output.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]));
    }
}
