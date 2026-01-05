use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::time;

#[derive(Clone, Debug)]
pub struct Toolset {
    paths: HashMap<String, PathBuf>,
}

impl Toolset {
    pub fn discover() -> Self {
        let mut paths = HashMap::new();
        for tool in KNOWN_TOOLS {
            if let Some(path) = find_in_path(tool) {
                paths.insert(tool.to_string(), path);
            }
        }
        Toolset { paths }
    }

    pub fn path(&self, name: &str) -> Option<&PathBuf> {
        self.paths.get(name)
    }

}

const KNOWN_TOOLS: &[&str] = &[
    "vipsthumbnail",
    "magick",
    "ffmpeg",
    "pdftoppm",
    "mutool",
    "gs",
    "rsvg-convert",
    "soffice",
    "pandoc",
    "pango-view",
    "bsdtar",
    "7z",
    "sqlite3",
    "openssl",
    "file",
];

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(path) {
            return meta.permissions().mode() & 0o111 != 0;
        }
        false
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[derive(Debug)]
pub struct CommandOutput {
    pub status: std::process::ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl CommandOutput {
    pub fn success(&self) -> bool {
        self.status.success()
    }
}

#[derive(Debug)]
pub enum CommandError {
    NotFound,
    Io(std::io::Error),
    Timeout(String),
    Failed(CommandOutput),
}

pub struct ToolRunner<'a> {
    tools: &'a Toolset,
    timeout: Duration,
    verbose: bool,
}

impl<'a> ToolRunner<'a> {
    pub fn new(tools: &'a Toolset, timeout: Duration, verbose: bool) -> Self {
        ToolRunner {
            tools,
            timeout,
            verbose,
        }
    }

    pub fn tool_path(&self, name: &str) -> Result<&Path, CommandError> {
        self.tools
            .path(name)
            .map(|p| p.as_path())
            .ok_or(CommandError::NotFound)
    }

    async fn run(
        &self,
        program: &Path,
        args: &[OsString],
        envs: &[(&str, OsString)],
        cwd: Option<&Path>,
    ) -> Result<CommandOutput, CommandError> {
        if self.verbose {
            eprintln!("cmd: {}", format_command(program, args));
        }

        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        for (k, v) in envs {
            cmd.env(k, v);
        }

        let mut child = cmd.spawn().map_err(CommandError::Io)?;
        let mut stdout = child.stdout.take().ok_or_else(|| {
            CommandError::Io(std::io::Error::new(
                std::io::ErrorKind::Other,
                "failed to capture stdout",
            ))
        })?;
        let mut stderr = child.stderr.take().ok_or_else(|| {
            CommandError::Io(std::io::Error::new(
                std::io::ErrorKind::Other,
                "failed to capture stderr",
            ))
        })?;

        let stdout_task = tokio::spawn(async move {
            let mut buffer = Vec::new();
            let _ = stdout.read_to_end(&mut buffer).await;
            buffer
        });

        let stderr_task = tokio::spawn(async move {
            let mut buffer = Vec::new();
            let _ = stderr.read_to_end(&mut buffer).await;
            buffer
        });

        let timeout = time::sleep(self.timeout);
        tokio::pin!(timeout);

        let status = tokio::select! {
            status = child.wait() => status.map_err(CommandError::Io)?,
            _ = &mut timeout => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                return Err(CommandError::Timeout(format_command(program, args)));
            }
        };

        let stdout = stdout_task.await.unwrap_or_default();
        let stderr = stderr_task.await.unwrap_or_default();

        Ok(CommandOutput {
            status,
            stdout,
            stderr,
        })
    }

    async fn run_checked(
        &self,
        program: &Path,
        args: &[OsString],
        envs: &[(&str, OsString)],
        cwd: Option<&Path>,
    ) -> Result<CommandOutput, CommandError> {
        let output = self.run(program, args, envs, cwd).await?;
        if output.success() {
            Ok(output)
        } else {
            Err(CommandError::Failed(output))
        }
    }

    pub async fn vipsthumbnail(
        &self,
        input: &Path,
        size: u32,
        output: &Path,
    ) -> Result<(), CommandError> {
        let program = self.tool_path("vipsthumbnail")?;
        let args = vec![
            input.as_os_str().to_os_string(),
            OsString::from("--size"),
            OsString::from(format!("{size}x{size}")),
            OsString::from("--output"),
            output.as_os_str().to_os_string(),
        ];
        self.run_checked(program, &args, &[], None).await?;
        Ok(())
    }

    pub async fn magick_thumbnail(
        &self,
        input: &Path,
        size: u32,
        output: &Path,
    ) -> Result<(), CommandError> {
        let program = self.tool_path("magick")?;
        let args = vec![
            input.as_os_str().to_os_string(),
            OsString::from("-auto-orient"),
            OsString::from("-thumbnail"),
            OsString::from(format!("{size}x{size}>")),
            output.as_os_str().to_os_string(),
        ];
        self.run_checked(program, &args, &[], None).await?;
        Ok(())
    }

    pub async fn magick_label(
        &self,
        label: &str,
        size: u32,
        output: &Path,
    ) -> Result<(), CommandError> {
        let program = self.tool_path("magick")?;
        let args = vec![
            OsString::from("-size"),
            OsString::from(format!("{size}x{size}")),
            OsString::from("-gravity"),
            OsString::from("center"),
            OsString::from("-pointsize"),
            OsString::from("24"),
            OsString::from(format!("label:{label}")),
            output.as_os_str().to_os_string(),
        ];
        self.run_checked(program, &args, &[], None).await?;
        Ok(())
    }

    pub async fn rsvg_convert(
        &self,
        input: &Path,
        size: u32,
        output: &Path,
    ) -> Result<(), CommandError> {
        let program = self.tool_path("rsvg-convert")?;
        let args = vec![
            OsString::from("-w"),
            OsString::from(size.to_string()),
            OsString::from("-h"),
            OsString::from(size.to_string()),
            OsString::from("-o"),
            output.as_os_str().to_os_string(),
            input.as_os_str().to_os_string(),
        ];
        self.run_checked(program, &args, &[], None).await?;
        Ok(())
    }

    pub async fn pdftoppm(
        &self,
        input: &Path,
        size: u32,
        page: u32,
        output_base: &Path,
    ) -> Result<PathBuf, CommandError> {
        let program = self.tool_path("pdftoppm")?;
        let args = vec![
            OsString::from("-f"),
            OsString::from(page.to_string()),
            OsString::from("-l"),
            OsString::from(page.to_string()),
            OsString::from("-singlefile"),
            OsString::from("-png"),
            OsString::from("-scale-to"),
            OsString::from(size.to_string()),
            input.as_os_str().to_os_string(),
            output_base.as_os_str().to_os_string(),
        ];
        self.run_checked(program, &args, &[], None).await?;
        Ok(output_base.with_extension("png"))
    }

    pub async fn mutool_draw(
        &self,
        input: &Path,
        size: u32,
        page: u32,
        output: &Path,
    ) -> Result<(), CommandError> {
        let program = self.tool_path("mutool")?;
        let args = vec![
            OsString::from("draw"),
            OsString::from("-o"),
            output.as_os_str().to_os_string(),
            OsString::from("-w"),
            OsString::from(size.to_string()),
            OsString::from("-h"),
            OsString::from(size.to_string()),
            OsString::from("-F"),
            OsString::from("png"),
            input.as_os_str().to_os_string(),
            OsString::from(page.to_string()),
        ];
        self.run_checked(program, &args, &[], None).await?;
        Ok(())
    }

    pub async fn ghostscript_pdf(
        &self,
        input: &Path,
        page: u32,
        output: &Path,
    ) -> Result<(), CommandError> {
        let program = self.tool_path("gs")?;
        let args = vec![
            OsString::from("-dSAFER"),
            OsString::from("-dBATCH"),
            OsString::from("-dNOPAUSE"),
            OsString::from("-sDEVICE=pngalpha"),
            OsString::from(format!("-dFirstPage={page}")),
            OsString::from(format!("-dLastPage={page}")),
            OsString::from("-r150"),
            OsString::from(format!("-sOutputFile={}", output.display())),
            input.as_os_str().to_os_string(),
        ];
        self.run_checked(program, &args, &[], None).await?;
        Ok(())
    }

    pub async fn ffmpeg_frame(
        &self,
        input: &Path,
        size: u32,
        output: &Path,
    ) -> Result<(), CommandError> {
        let program = self.tool_path("ffmpeg")?;
        let args = vec![
            OsString::from("-hide_banner"),
            OsString::from("-loglevel"),
            OsString::from("error"),
            OsString::from("-y"),
            OsString::from("-ss"),
            OsString::from("00:00:03"),
            OsString::from("-i"),
            input.as_os_str().to_os_string(),
            OsString::from("-frames:v"),
            OsString::from("1"),
            OsString::from("-vf"),
            OsString::from(format!("scale={size}:-1")),
            output.as_os_str().to_os_string(),
        ];
        self.run_checked(program, &args, &[], None).await?;
        Ok(())
    }

    pub async fn ffmpeg_cover(&self, input: &Path, output: &Path) -> Result<(), CommandError> {
        let program = self.tool_path("ffmpeg")?;
        let args = vec![
            OsString::from("-hide_banner"),
            OsString::from("-loglevel"),
            OsString::from("error"),
            OsString::from("-y"),
            OsString::from("-i"),
            input.as_os_str().to_os_string(),
            OsString::from("-an"),
            OsString::from("-vcodec"),
            OsString::from("copy"),
            output.as_os_str().to_os_string(),
        ];
        self.run_checked(program, &args, &[], None).await?;
        Ok(())
    }

    pub async fn ffmpeg_waveform(
        &self,
        input: &Path,
        size: u32,
        output: &Path,
    ) -> Result<(), CommandError> {
        let program = self.tool_path("ffmpeg")?;
        let args = vec![
            OsString::from("-hide_banner"),
            OsString::from("-loglevel"),
            OsString::from("error"),
            OsString::from("-y"),
            OsString::from("-i"),
            input.as_os_str().to_os_string(),
            OsString::from("-filter_complex"),
            OsString::from(format!("showwavespic=s={size}x{size}")),
            OsString::from("-frames:v"),
            OsString::from("1"),
            output.as_os_str().to_os_string(),
        ];
        self.run_checked(program, &args, &[], None).await?;
        Ok(())
    }

    pub async fn soffice_convert_pdf(
        &self,
        input: &Path,
        out_dir: &Path,
        home: &Path,
    ) -> Result<(), CommandError> {
        let program = self.tool_path("soffice")?;
        let args = vec![
            OsString::from("--headless"),
            OsString::from("--nologo"),
            OsString::from("--nolockcheck"),
            OsString::from("--nodefault"),
            OsString::from("--norestore"),
            OsString::from("--convert-to"),
            OsString::from("pdf"),
            OsString::from("--outdir"),
            out_dir.as_os_str().to_os_string(),
            input.as_os_str().to_os_string(),
        ];
        let envs = [("HOME", home.as_os_str().to_os_string())];
        self.run_checked(program, &args, &envs, None).await?;
        Ok(())
    }

    pub async fn pandoc_to_plain(&self, input: &Path, output: &Path) -> Result<(), CommandError> {
        let program = self.tool_path("pandoc")?;
        let args = vec![
            OsString::from("-t"),
            OsString::from("plain"),
            OsString::from("-o"),
            output.as_os_str().to_os_string(),
            input.as_os_str().to_os_string(),
        ];
        self.run_checked(program, &args, &[], None).await?;
        Ok(())
    }

    pub async fn pango_view(
        &self,
        input: &Path,
        font: &str,
        width: u32,
        margin: u32,
        output: &Path,
    ) -> Result<(), CommandError> {
        let program = self.tool_path("pango-view")?;
        let args = vec![
            OsString::from(format!("--font={font}")),
            OsString::from(format!("--width={width}")),
            OsString::from(format!("--margin={margin}")),
            OsString::from("--no-display"),
            OsString::from(format!("--output={}", output.display())),
            input.as_os_str().to_os_string(),
        ];
        self.run_checked(program, &args, &[], None).await?;
        Ok(())
    }

    pub async fn bsdtar_list(&self, input: &Path) -> Result<String, CommandError> {
        let program = self.tool_path("bsdtar")?;
        let args = vec![OsString::from("-tf"), input.as_os_str().to_os_string()];
        let output = self.run_checked(program, &args, &[], None).await?;
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    pub async fn sevenz_list(&self, input: &Path) -> Result<String, CommandError> {
        let program = self.tool_path("7z")?;
        let args = vec![
            OsString::from("l"),
            OsString::from("-ba"),
            input.as_os_str().to_os_string(),
        ];
        let output = self.run_checked(program, &args, &[], None).await?;
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    pub async fn sqlite_tables(&self, input: &Path) -> Result<String, CommandError> {
        let program = self.tool_path("sqlite3")?;
        let args = vec![input.as_os_str().to_os_string(), OsString::from(".tables")];
        let output = self.run_checked(program, &args, &[], None).await?;
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    pub async fn sqlite_schema(&self, input: &Path) -> Result<String, CommandError> {
        let program = self.tool_path("sqlite3")?;
        let args = vec![
            input.as_os_str().to_os_string(),
            OsString::from(
                "select name, type from sqlite_master where type in ('table','view') order by type, name limit 50;",
            ),
        ];
        let output = self.run_checked(program, &args, &[], None).await?;
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    pub async fn openssl_x509(&self, input: &Path) -> Result<String, CommandError> {
        let program = self.tool_path("openssl")?;
        let args = vec![
            OsString::from("x509"),
            OsString::from("-in"),
            input.as_os_str().to_os_string(),
            OsString::from("-noout"),
            OsString::from("-subject"),
            OsString::from("-issuer"),
            OsString::from("-dates"),
            OsString::from("-fingerprint"),
            OsString::from("-sha256"),
        ];
        let output = self.run_checked(program, &args, &[], None).await?;
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    pub async fn openssl_pkcs12(&self, input: &Path) -> Result<String, CommandError> {
        let program = self.tool_path("openssl")?;
        let args = vec![
            OsString::from("pkcs12"),
            OsString::from("-in"),
            input.as_os_str().to_os_string(),
            OsString::from("-nokeys"),
            OsString::from("-passin"),
            OsString::from("pass:"),
            OsString::from("-info"),
        ];
        let output = self.run_checked(program, &args, &[], None).await?;
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    pub async fn file_mime(&self, input: &Path) -> Result<String, CommandError> {
        let program = self.tool_path("file")?;
        let args = vec![
            OsString::from("--mime-type"),
            OsString::from("-b"),
            input.as_os_str().to_os_string(),
        ];
        let output = self.run_checked(program, &args, &[], None).await?;
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }
}

fn format_command(program: &Path, args: &[OsString]) -> String {
    let mut parts = Vec::with_capacity(args.len() + 1);
    parts.push(os_to_string(program.as_os_str()));
    parts.extend(args.iter().map(|a| os_to_string(a.as_os_str())));
    parts.join(" ")
}

fn os_to_string(value: &OsStr) -> String {
    value.to_string_lossy().to_string()
}
