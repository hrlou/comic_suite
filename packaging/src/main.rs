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
            "-p",
            "comic_explorer_thumbnail",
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
    config.resources = Some(installer_resources(&root, &target_dir));
    let nsis = config.nsis.as_mut().ok_or("NSIS configuration missing")?;
    nsis.template = Some(root.join("packaging").join("installer.nsi"));
    nsis.preinstall_section = Some(include_str!("../path.nsh").to_owned());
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

fn installer_resources(
    root: &std::path::Path,
    target_dir: &std::path::Path,
) -> Vec<cargo_packager::config::Resource> {
    [
        (
            root.join("packaging").join("path.ps1"),
            "comic-suite-path.ps1",
        ),
        (
            root.join("comic_explorer_thumbnail").join("register.ps1"),
            "comic-suite-thumbnail.ps1",
        ),
        (
            target_dir
                .join("release")
                .join("comic_explorer_thumbnail.dll"),
            "comic_explorer_thumbnail.dll",
        ),
        (root.join("README.md"), "README.md"),
        (root.join("LICENSE.md"), "LICENSE.md"),
        (root.join("docs"), "docs"),
        (root.join("plugins"), "plugins"),
    ]
    .into_iter()
    .map(|(src, target)| cargo_packager::config::Resource::Mapped {
        src: src.to_string_lossy().into_owned(),
        target: PathBuf::from(target),
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn installer_bundles_documentation_and_thumbnail_provider() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf();
        let resources = installer_resources(&root, &root.join("target"));
        let targets = resources
            .iter()
            .map(|resource| match resource {
                cargo_packager::config::Resource::Mapped { target, .. } => target.as_path(),
                _ => panic!("expected mapped resource"),
            })
            .collect::<Vec<_>>();
        for expected in [
            "README.md",
            "LICENSE.md",
            "docs",
            "comic_explorer_thumbnail.dll",
            "comic-suite-thumbnail.ps1",
            "comic-suite-path.ps1",
            "plugins",
        ] {
            assert!(targets.contains(&std::path::Path::new(expected)));
        }
    }

    #[test]
    fn integration_hooks_follow_file_copy_and_uninstall_check() {
        let template = include_str!("../installer.nsi");
        let install = template.find("Section Install\n").unwrap();
        let copy = template[install..].find("; Copy resources").unwrap();
        let hook = template[install..]
            .find("!insertmacro ComicSuiteInstallIntegration")
            .unwrap();
        assert!(copy < hook);
        let uninstall = template.find("Section Uninstall\n").unwrap();
        let check = template[uninstall..]
            .find("!insertmacro CheckIfAppIsRunning")
            .unwrap();
        let hook = template[uninstall..]
            .find("!insertmacro ComicSuiteUninstallIntegration")
            .unwrap();
        let delete = template[uninstall..].find("; Delete resources").unwrap();
        assert!(check < hook && hook < delete);
    }
}
