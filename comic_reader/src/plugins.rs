//! Discovery and metadata for user-installed reader plugins.

use mlua::{Function, Lua, LuaOptions, StdLib, Table};
use serde::Deserialize;
use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct PluginMetadata {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default = "default_entry_point")]
    pub entry_point: String,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(skip)]
    pub directory: PathBuf,
}

#[derive(Debug, Deserialize)]
struct PluginFile {
    plugin: PluginMetadata,
}

#[derive(Clone, Debug)]
pub struct PluginManager {
    root: PathBuf,
    plugins: Vec<PluginMetadata>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginSearchResult {
    pub title: String,
    pub image_url: String,
    pub pages: Vec<String>,
    pub comic_url: Option<String>,
    pub kind: String,
}

pub fn materialize_result(
    plugin: &PluginMetadata,
    result: &PluginSearchResult,
) -> Result<PathBuf, String> {
    let root = plugin_directory()?
        .parent()
        .ok_or_else(|| "Plugin directory has no parent".to_string())?
        .join("plugin-bookmarks")
        .join(safe_component(&plugin.name));
    let mut hasher = DefaultHasher::new();
    result.pages.hash(&mut hasher);
    let directory = root.join(format!(
        "{}-{:016x}",
        safe_component(&result.title),
        hasher.finish()
    ));
    fs::create_dir_all(&directory)
        .map_err(|error| format!("Could not create {}: {error}", directory.display()))?;
    let mut manifest = comic_archive::model::Manifest::default();
    manifest.meta.title = result.title.clone();
    manifest.meta.author = plugin.name.clone();
    let pages = if result.pages.is_empty() {
        vec![result.image_url.clone()]
    } else {
        result.pages.clone()
    };
    manifest.pages = pages
        .into_iter()
        .map(|filename| comic_archive::model::PageMetadata {
            filename,
            title: result.title.clone(),
            ..Default::default()
        })
        .collect();
    let contents = toml::to_string_pretty(&manifest)
        .map_err(|error| format!("Could not serialize plugin result: {error}"))?;
    fs::write(directory.join("manifest.toml"), contents)
        .map_err(|error| format!("Could not save plugin result: {error}"))?;
    Ok(directory)
}

fn safe_component(value: &str) -> String {
    let value: String = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
                character
            } else {
                '_'
            }
        })
        .collect();
    let value = value.trim_matches('_');
    if value.is_empty() {
        "plugin".to_owned()
    } else {
        value.chars().take(80).collect()
    }
}

fn default_entry_point() -> String {
    "plugin.lua".to_owned()
}

impl PluginMetadata {
    fn load(directory: &Path) -> Result<Self, String> {
        let metadata_path = directory.join("plugin.toml");
        let contents = fs::read_to_string(&metadata_path)
            .map_err(|error| format!("Could not read {}: {error}", metadata_path.display()))?;
        let mut metadata: PluginMetadata = toml::from_str::<PluginFile>(&contents)
            .map_err(|error| format!("Could not parse {}: {error}", metadata_path.display()))?
            .plugin;
        if metadata.name.trim().is_empty() {
            return Err(format!(
                "Plugin metadata in {} has no name",
                metadata_path.display()
            ));
        }
        if metadata.version.trim().is_empty() {
            return Err(format!("Plugin {} has no version", metadata.name));
        }
        let entry_point = Path::new(&metadata.entry_point);
        if entry_point.is_absolute()
            || entry_point
                .components()
                .any(|component| component == std::path::Component::ParentDir)
        {
            return Err(format!(
                "Plugin {} has an unsafe entry point",
                metadata.name
            ));
        }
        if !directory.join(entry_point).is_file() {
            return Err(format!(
                "Plugin {} is missing entry point {}",
                metadata.name,
                entry_point.display()
            ));
        }
        if let Some(icon) = &metadata.icon {
            let icon_path = Path::new(icon);
            if icon_path.is_absolute()
                || icon_path
                    .components()
                    .any(|component| component == std::path::Component::ParentDir)
            {
                return Err(format!("Plugin {} has an unsafe icon path", metadata.name));
            }
            if !directory.join(icon_path).is_file() {
                return Err(format!(
                    "Plugin {} is missing icon {}",
                    metadata.name,
                    icon_path.display()
                ));
            }
        }
        metadata.directory = directory.to_path_buf();
        Ok(metadata)
    }

    pub fn entry_path(&self) -> PathBuf {
        self.directory.join(&self.entry_point)
    }

    pub fn icon_path(&self) -> Option<PathBuf> {
        self.icon.as_ref().map(|icon| self.directory.join(icon))
    }
}

impl PluginManager {
    pub fn load() -> Result<Self, String> {
        let root = plugin_directory()?;
        fs::create_dir_all(&root)
            .map_err(|error| format!("Could not create {}: {error}", root.display()))?;
        Self::load_from_directory(root)
    }

    fn load_from_directory(root: PathBuf) -> Result<Self, String> {
        let mut plugins = Vec::new();
        let entries = fs::read_dir(&root)
            .map_err(|error| format!("Could not scan {}: {error}", root.display()))?;
        for entry in entries {
            let entry = entry.map_err(|error| format!("Could not scan plugins: {error}"))?;
            if !entry
                .file_type()
                .map_err(|error| error.to_string())?
                .is_dir()
            {
                continue;
            }
            if entry.path().join("plugin.toml").is_file() {
                plugins.push(PluginMetadata::load(&entry.path())?);
            }
        }
        plugins.sort_by_key(|plugin| plugin.name.to_lowercase());
        Ok(Self { root, plugins })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn plugins(&self) -> &[PluginMetadata] {
        &self.plugins
    }

    pub fn search(
        &self,
        plugin: &PluginMetadata,
        query: &str,
    ) -> Result<Vec<PluginSearchResult>, String> {
        let script = fs::read_to_string(plugin.entry_path()).map_err(|error| {
            format!("Could not read {}: {error}", plugin.entry_path().display())
        })?;
        let lua = Lua::new_with(StdLib::TABLE | StdLib::STRING, LuaOptions::default())
            .map_err(|error| format!("Could not create Lua runtime: {error}"))?;
        let http_get = lua
            .create_function(|_, url: String| {
                reqwest::blocking::get(&url)
                    .map_err(mlua::Error::external)?
                    .error_for_status()
                    .map_err(mlua::Error::external)?
                    .text()
                    .map_err(mlua::Error::external)
            })
            .map_err(|error| format!("Could not register http_get: {error}"))?;
        let html_escape = lua
            .create_function(|_, value: String| Ok(percent_encode(&value)))
            .map_err(|error| format!("Could not register html_escape: {error}"))?;
        let gallery_dl_search = lua
            .create_function(|_, query: String| {
                let executable = if cfg!(windows) {
                    "gallery-dl.exe"
                } else {
                    "gallery-dl"
                };
                let output = Command::new(executable)
                    .arg("-G")
                    .arg(&query)
                    .output()
                    .map_err(mlua::Error::external)?;
                if !output.status.success() {
                    return Err(mlua::Error::external(format!(
                        "{executable} exited with {}: {}",
                        output.status,
                        String::from_utf8_lossy(&output.stderr).trim()
                    )));
                }
                String::from_utf8(output.stdout).map_err(mlua::Error::external)
            })
            .map_err(|error| format!("Could not register gallery_dl_search: {error}"))?;
        let globals = lua.globals();
        globals
            .set("http_get", http_get)
            .and_then(|_| globals.set("html_escape", html_escape))
            .and_then(|_| globals.set("gallery_dl_search", gallery_dl_search))
            .map_err(|error| format!("Could not initialize plugin API: {error}"))?;
        lua.load(&script)
            .exec()
            .map_err(|error| format!("Plugin {} failed to load: {error}", plugin.name))?;
        let search: Function = globals
            .get("search")
            .map_err(|error| format!("Plugin {} has no search function: {error}", plugin.name))?;
        let response: Table = search
            .call(query.to_owned())
            .map_err(|error| format!("Plugin {} search failed: {error}", plugin.name))?;
        let results: Table = response
            .get("results")
            .map_err(|error| format!("Plugin {} returned invalid results: {error}", plugin.name))?;
        results
            .sequence_values::<Table>()
            .map(|result| {
                let result = result.map_err(|error| format!("Invalid plugin result: {error}"))?;
                let title = result
                    .get::<Option<String>>("title")
                    .map_err(|error| format!("Invalid plugin result title: {error}"))?
                    .unwrap_or_else(|| "Untitled result".to_owned());
                let image_url = result
                    .get::<Option<String>>("image_url")
                    .map_err(|error| format!("Invalid plugin image URL: {error}"))?
                    .unwrap_or_default();
                let pages = result
                    .get::<Option<Table>>("pages")
                    .map_err(|error| format!("Invalid plugin pages: {error}"))?
                    .map(|pages| {
                        pages
                            .sequence_values::<String>()
                            .collect::<Result<Vec<_>, _>>()
                    })
                    .transpose()
                    .map_err(|error| format!("Invalid plugin page URL: {error}"))?
                    .unwrap_or_default();
                if image_url.is_empty() && pages.is_empty() {
                    return Err("Plugin result has no image_url or pages".to_owned());
                }
                let image_url = if image_url.is_empty() {
                    pages.first().cloned().unwrap_or_default()
                } else {
                    image_url
                };
                let comic_url = result
                    .get::<Option<String>>("comic_url")
                    .map_err(|error| format!("Invalid plugin comic URL: {error}"))?;
                let kind = result
                    .get::<Option<String>>("kind")
                    .map_err(|error| format!("Invalid plugin result kind: {error}"))?
                    .unwrap_or_else(|| "image".to_owned());
                Ok(PluginSearchResult {
                    title,
                    image_url,
                    pages,
                    comic_url,
                    kind,
                })
            })
            .collect()
    }
}

fn percent_encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(byte).to_string()
            }
            byte => format!("%{byte:02X}"),
        })
        .collect()
}

pub fn plugin_directory() -> Result<PathBuf, String> {
    directories::ProjectDirs::from("com", "comic-suite", "Comic Suite")
        .and_then(|dirs| dirs.data_dir().parent().map(|path| path.join("plugins")))
        .ok_or_else(|| "Unable to determine the plugin directory".to_string())
}

#[cfg(test)]
mod tests {
    use super::PluginManager;
    use std::fs;

    #[test]
    fn discovers_and_sorts_valid_plugins() {
        let root = tempfile::tempdir().unwrap();
        for (directory, name) in [("zeta", "Zeta"), ("alpha", "Alpha")] {
            let plugin = root.path().join(directory);
            fs::create_dir(&plugin).unwrap();
            fs::write(
                plugin.join("plugin.toml"),
                format!("[plugin]\nname = \"{name}\"\nversion = \"1.0.0\"\n"),
            )
            .unwrap();
            fs::write(
                plugin.join("plugin.lua"),
                "function search(query) return {} end",
            )
            .unwrap();
        }
        let manager = PluginManager::load_from_directory(root.path().to_path_buf()).unwrap();
        assert_eq!(
            manager
                .plugins()
                .iter()
                .map(|plugin| plugin.name.as_str())
                .collect::<Vec<_>>(),
            ["Alpha", "Zeta"]
        );
    }

    #[test]
    fn rejects_entry_points_outside_plugin_directory() {
        let root = tempfile::tempdir().unwrap();
        let plugin = root.path().join("unsafe");
        fs::create_dir(&plugin).unwrap();
        fs::write(
            plugin.join("plugin.toml"),
            "[plugin]\nname = \"Unsafe\"\nversion = \"1.0.0\"\nentry_point = \"../plugin.lua\"\n",
        )
        .unwrap();
        assert!(PluginManager::load_from_directory(root.path().to_path_buf()).is_err());
    }

    #[test]
    fn executes_a_plugin_search_and_parses_results() {
        let root = tempfile::tempdir().unwrap();
        let plugin_directory = root.path().join("example");
        fs::create_dir(&plugin_directory).unwrap();
        fs::write(
            plugin_directory.join("plugin.toml"),
            "[plugin]\nname = \"Example\"\nversion = \"1.0.0\"\n",
        )
        .unwrap();
        fs::write(
            plugin_directory.join("plugin.lua"),
            r#"
                function search(query)
                    return { results = {{
                        title = query,
                        image_url = "https://example.test/image.png",
                        pages = {"https://example.test/image.png", "https://example.test/second.png"},
                        kind = "comic"
                    }} }
                end
            "#,
        )
        .unwrap();
        let manager = PluginManager::load_from_directory(root.path().to_path_buf()).unwrap();
        let result = manager.search(&manager.plugins()[0], "cats").unwrap();
        assert_eq!(result[0].title, "cats");
        assert_eq!(result[0].image_url, "https://example.test/image.png");
        assert_eq!(result[0].pages.len(), 2);
    }
}
