use std::{error::Error, path::PathBuf, process::Command};

fn main() -> Result<(), Box<dyn Error>> {
    if !cfg!(target_os = "windows") {
        return Err("The Windows installer must be built on Windows".into());
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("Packaging directory has no workspace root")?
        .to_path_buf();
    let target_dir = root.join("target");
    let status = Command::new(env!("CARGO"))
        .current_dir(&root)
        .args([
            "build",
            "--release",
            "--all-features",
            "-p",
            "comic_reader",
            "-p",
            "comic_thumbgen",
            "-p",
            "comic_editor",
            "--target-dir",
        ])
        .arg(&target_dir)
        .status()?;
    if !status.success() {
        return Err(format!("Release build failed: {status}").into());
    }

    let manifest: toml::Value = toml::from_str(&std::fs::read_to_string(
        root.join("comic_reader").join("Cargo.toml"),
    )?)?;
    let version = manifest["package"]["version"]
        .as_str()
        .ok_or("Reader package version is missing")?;
    let mut config: cargo_packager::Config = toml::from_str(include_str!("../Packager.toml"))?;
    config.version = version.to_owned();
    config.out_dir = target_dir.join("installer");
    config.binaries_dir = Some(target_dir.join("release"));
    config.icons = Some(vec![
        root.join("comic_reader")
            .join("assets")
            .join("app_icon.ico")
            .to_string_lossy()
            .into_owned(),
    ]);
    config.license_file = Some(root.join("LICENSE.md"));
    let path_script = root.join("packaging").join("path.ps1");
    config.resources = Some(vec![cargo_packager::config::Resource::Mapped {
        src: path_script.to_string_lossy().into_owned(),
        target: PathBuf::from("comic-suite-path.ps1"),
    }]);
    let nsis = config.nsis.as_mut().ok_or("NSIS configuration missing")?;
    nsis.preinstall_section = Some(include_str!("../path.nsh").replace(
        "@PATH_SCRIPT@",
        &path_script.to_string_lossy().replace('$', "$$"),
    ));
    std::fs::create_dir_all(&config.out_dir)?;
    let packages = cargo_packager::package(&config)?;
    if packages.is_empty() {
        return Err("No installer was produced".into());
    }
    for package in packages {
        for path in package.paths {
            println!("Installer: {}", path.display());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn installer_configuration_contains_all_tools_and_associations() {
        let config: cargo_packager::Config =
            toml::from_str(include_str!("../Packager.toml")).unwrap();
        assert_eq!(
            config
                .binaries
                .iter()
                .map(|binary| (binary.path.to_str().unwrap(), binary.main))
                .collect::<Vec<_>>(),
            vec![
                ("comic_reader", true),
                ("comic_thumbgen", false),
                ("comic_editor", false),
            ]
        );
        assert_eq!(
            config.file_associations.unwrap()[0].extensions,
            vec!["cbz", "cbr", "cb7"]
        );
        assert_eq!(
            config.formats.unwrap(),
            vec![cargo_packager::PackageFormat::Nsis]
        );
    }
}
