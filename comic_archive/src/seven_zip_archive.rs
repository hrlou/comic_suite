//! 7z backend that extracts entries to a managed temporary directory.

use crate::error::*;
use crate::is_supported_format;
use crate::prelude::*;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;
use walkdir;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Reads supported images extracted by the external `7z` command.
pub struct SevenZipImageArchive {
    #[allow(dead_code)]
    path: PathBuf,
    entries: Vec<String>,
    temp_dir: TempDir,
}

impl SevenZipImageArchive {
    /// Extract an archive to a temporary directory and index its images.
    ///
    /// Requires `7z` on `PATH` or in a standard Windows installation directory;
    /// extracted files are removed when this backend is dropped.
    pub fn new(path: &Path) -> Result<Self, ArchiveError> {
        let temp_dir = tempfile::tempdir()?;
        log::info!("Extracting all files from archive: {:?}", path);

        let args = [
            std::ffi::OsString::from("x"),
            path.as_os_str().to_owned(),
            format!("-o{}", temp_dir.path().display()).into(),
        ];
        let output = run_7z(&args, None)
            .map_err(|error| ArchiveError::Other(format!("Failed to run 7z: {error}")))?;
        if !output.status.success() {
            return Err(ArchiveError::Other(format!(
                "7z failed to extract archive ({}): {}",
                output.status,
                command_error_output(&output)
            )));
        }

        // Recursively collect all supported image files from temp_dir
        let mut entries = Vec::new();
        for entry in walkdir::WalkDir::new(temp_dir.path())
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
        {
            let rel_path = entry
                .path()
                .strip_prefix(temp_dir.path())
                .unwrap()
                .to_string_lossy()
                .to_string();
            let rel_path_lower = rel_path.to_lowercase();
            log::info!("found extracted file: '{}'", rel_path);
            if !rel_path
                .split(['/', '\\'])
                .any(|component| component.starts_with("._"))
                && is_supported_format!(&rel_path_lower)
            {
                log::info!("accepted image: '{}'", rel_path);
                entries.push(rel_path);
            }
        }
        entries.sort();
        log::info!("Archive entries: {:?}", entries);

        Ok(Self {
            path: path.to_path_buf(),
            entries,
            temp_dir,
        })
    }

    fn read_file_by_name_sync(&self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        let extracted_path = self.temp_dir.path().join(filename);
        log::info!("Reading extracted file at {:?}", extracted_path);

        if !extracted_path.exists() {
            log::info!("Extracted file not found: {:?}", extracted_path);
            return Err(ArchiveError::NoImages);
        }

        let mut file = fs::File::open(&extracted_path).map_err(|_| ArchiveError::NoImages)?;
        let mut buffer = Vec::new();
        file.read_to_end(&mut buffer)
            .map_err(|_| ArchiveError::NoImages)?;
        log::info!(
            "Successfully read {} bytes from {:?}",
            buffer.len(),
            extracted_path
        );
        Ok(buffer)
    }
}

fn run_7z(args: &[std::ffi::OsString], current_dir: Option<&Path>) -> std::io::Result<Output> {
    let programs = vec![PathBuf::from("7z")];
    #[cfg(windows)]
    let programs = {
        let mut programs = programs;
        for variable in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(directory) = std::env::var_os(variable) {
                programs.push(PathBuf::from(directory).join("7-Zip").join("7z.exe"));
            }
        }
        programs
    };
    run_7z_with_programs(&programs, args, current_dir)
}

fn run_7z_with_programs(
    programs: &[PathBuf],
    args: &[std::ffi::OsString],
    current_dir: Option<&Path>,
) -> std::io::Result<Output> {
    for program in programs {
        let mut command = Command::new(program);
        command.args(args).stdin(Stdio::null());
        if let Some(directory) = current_dir {
            command.current_dir(directory);
        }
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW);

        match command.output() {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            result => return result,
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "7z was not found on PATH or in a standard Windows 7-Zip installation directory",
    ))
}

fn command_error_output(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let details = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    if details.is_empty() {
        "no diagnostic output".to_string()
    } else {
        details.to_string()
    }
}

fn write_manifest_to_archive(path: &Path, manifest: &str) -> Result<(), ArchiveError> {
    let archive_path = path
        .canonicalize()
        .map_err(|error| ArchiveError::ManifestError(error.to_string()))?;
    let source_dir =
        tempfile::tempdir().map_err(|error| ArchiveError::ManifestError(error.to_string()))?;
    fs::write(source_dir.path().join("manifest.toml"), manifest)
        .map_err(|error| ArchiveError::ManifestError(error.to_string()))?;

    let args = [
        "u".into(),
        "-y".into(),
        archive_path.into_os_string(),
        "manifest.toml".into(),
    ];
    let output = run_7z(&args, Some(source_dir.path()))
        .map_err(|error| ArchiveError::ManifestError(format!("Failed to run 7z: {error}")))?;
    if !output.status.success() {
        return Err(ArchiveError::ManifestError(format!(
            "7z failed to update the comic manifest ({}): {}",
            output.status,
            command_error_output(&output)
        )));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tries_next_program_when_first_is_missing() {
        let directory = tempfile::tempdir().unwrap();
        let programs = [
            directory.path().join("missing-7z"),
            std::env::current_exe().unwrap(),
        ];
        let output = run_7z_with_programs(&programs, &["--list".into()], None).unwrap();
        assert!(output.status.success());
    }

    #[test]
    fn reports_missing_program() {
        let directory = tempfile::tempdir().unwrap();
        let missing = directory.path().join("missing-7z");
        let error = run_7z_with_programs(&[missing], &[], None).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
        assert!(error.to_string().contains("7z was not found"));
    }
}

#[cfg(feature = "async")]
#[async_trait::async_trait]
impl ImageArchiveTrait for SevenZipImageArchive {
    fn list_images(&self) -> Vec<String> {
        self.entries.clone()
    }

    fn read_image_by_name_sync(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        self.read_file_by_name_sync(filename)
    }

    async fn read_image_by_name(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        let temp_dir_path = self.temp_dir.path().to_path_buf();
        let filename = filename.to_string();
        tokio::task::spawn_blocking(move || {
            let extracted_path = temp_dir_path.join(&filename);
            log::info!("Reading extracted file at {:?}", extracted_path);

            if !extracted_path.exists() {
                log::info!("Extracted file not found: {:?}", extracted_path);
                return Err(ArchiveError::NoImages);
            }

            let mut file = fs::File::open(&extracted_path).map_err(|_| ArchiveError::NoImages)?;
            let mut buffer = Vec::new();
            file.read_to_end(&mut buffer)
                .map_err(|_| ArchiveError::NoImages)?;
            log::info!(
                "Successfully read {} bytes from {:?}",
                buffer.len(),
                extracted_path
            );
            Ok(buffer)
        })
        .await
        .unwrap_or_else(|e| Err(ArchiveError::TaskFailed(format!("Join error: {e}"))))
    }

    async fn read_manifest_string(&self) -> Result<String, ArchiveError> {
        let temp_dir_path = self.temp_dir.path().to_path_buf();
        let filename = "manifest.toml".to_string();
        let buffer = tokio::task::spawn_blocking(move || {
            let extracted_path = temp_dir_path.join(&filename);
            log::info!("Reading extracted file at {:?}", extracted_path);

            if !extracted_path.exists() {
                log::info!("Extracted file not found: {:?}", extracted_path);
                return Err(ArchiveError::NoImages);
            }

            let mut file = fs::File::open(&extracted_path).map_err(|_| ArchiveError::NoImages)?;
            let mut buffer = Vec::new();
            file.read_to_end(&mut buffer)
                .map_err(|_| ArchiveError::NoImages)?;
            log::info!(
                "Successfully read {} bytes from {:?}",
                buffer.len(),
                extracted_path
            );
            Ok(buffer)
        })
        .await
        .unwrap_or_else(|e| Err(ArchiveError::TaskFailed(format!("Join error: {e}"))))?;
        String::from_utf8(buffer)
            .map_err(|_| ArchiveError::ManifestError("manifest.toml is not valid UTF-8".into()))
    }

    async fn read_manifest(&self) -> Result<Manifest, ArchiveError> {
        let manifest_str = self.read_manifest_string().await?;
        let manifest: Manifest = toml::from_str(&manifest_str)
            .map_err(|e| ArchiveError::ManifestError(format!("Invalid TOML: {}", e)))?;
        Ok(manifest)
    }

    async fn write_manifest(&mut self, manifest: &Manifest) -> Result<(), ArchiveError> {
        let contents = toml::to_string_pretty(manifest)
            .map_err(|error| ArchiveError::ManifestError(error.to_string()))?;
        let archive_path = self.path.clone();
        let command_contents = contents.clone();
        tokio::task::spawn_blocking(move || {
            write_manifest_to_archive(&archive_path, &command_contents)
        })
        .await
        .map_err(|error| ArchiveError::TaskFailed(format!("7z manifest task failed: {error}")))??;
        fs::write(self.temp_dir.path().join("manifest.toml"), contents)
            .map_err(|error| ArchiveError::ManifestError(error.to_string()))?;
        Ok(())
    }
}

#[cfg(not(feature = "async"))]
// #[async_trait::async_trait]
impl ImageArchiveTrait for SevenZipImageArchive {
    fn list_images(&self) -> Vec<String> {
        self.entries.clone()
    }

    fn read_image_by_name(&mut self, filename: &str) -> Result<Vec<u8>, ArchiveError> {
        self.read_file_by_name_sync(filename)
    }

    fn read_manifest_string(&self) -> Result<String, ArchiveError> {
        match self.read_file_by_name_sync("manifest.toml") {
            Ok(buffer) => String::from_utf8(buffer).map_err(|_| {
                ArchiveError::ManifestError("manifest.toml is not valid UTF-8".into())
            }),
            Err(_) => {
                log::info!("manifest.toml not found in archive");
                Err(ArchiveError::ManifestError(
                    "manifest.toml not found".into(),
                ))
            }
        }
    }

    fn read_manifest(&self) -> Result<Manifest, ArchiveError> {
        let manifest_str = self.read_manifest_string()?;
        let manifest: Manifest = toml::from_str(&manifest_str)
            .map_err(|e| ArchiveError::ManifestError(format!("Invalid TOML: {}", e)))?;
        Ok(manifest)
    }

    fn write_manifest(&mut self, manifest: &Manifest) -> Result<(), ArchiveError> {
        let contents = toml::to_string_pretty(manifest)
            .map_err(|error| ArchiveError::ManifestError(error.to_string()))?;
        write_manifest_to_archive(&self.path, &contents)?;
        fs::write(self.temp_dir.path().join("manifest.toml"), contents)
            .map_err(|error| ArchiveError::ManifestError(error.to_string()))?;
        Ok(())
    }
}
