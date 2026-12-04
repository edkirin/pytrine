//! Icons for files by name and extension, shared by the explorer, the
//! preview tabs and quick open.

use std::path::Path;

use gpui_kit::component::Icon;
use gpui_kit::{Hsla, Styled as _};

use crate::assets::ExtraIcon;
use crate::theme::ThemeColors;

/// Color group of a file type; each maps to a theme color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Python,
    Test,
    Config,
    Data,
    Doc,
    Media,
    Shell,
    Web,
    Other,
}

impl FileKind {
    pub fn color(self, c: &ThemeColors) -> Hsla {
        match self {
            FileKind::Python => c.icon_python,
            FileKind::Test => c.icon_test,
            FileKind::Config => c.icon_config,
            FileKind::Data => c.icon_data,
            FileKind::Doc => c.icon_doc,
            FileKind::Media => c.icon_media,
            FileKind::Shell => c.icon_shell,
            FileKind::Web => c.icon_web,
            FileKind::Other => c.icon_file,
        }
    }
}

/// Icon name and kind for a file, from its name first, then its extension.
pub fn file_type(path: &Path) -> (ExtraIcon, FileKind) {
    use ExtraIcon as I;
    use FileKind as K;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let by_name = match name.as_str() {
        "conftest.py" => Some((I::FileCog, K::Test)),
        "pyproject.toml"
        | "setup.cfg"
        | "pytest.ini"
        | "tox.ini"
        | "mypy.ini"
        | "ruff.toml"
        | ".ruff.toml"
        | ".flake8"
        | ".pylintrc"
        | ".coveragerc"
        | ".editorconfig"
        | ".python-version"
        | ".pre-commit-config.yaml" => Some((I::FileCog, K::Config)),
        "setup.py" | "manage.py" | "noxfile.py" => Some((I::FileCog, K::Python)),
        "uv.lock" | "poetry.lock" | "pdm.lock" | "pipfile.lock" | "cargo.lock" => {
            Some((I::FileLock, K::Other))
        }
        "pipfile" | "cargo.toml" | "package.json" => Some((I::Package, K::Config)),
        "dockerfile" | "containerfile" | ".dockerignore" | "compose.yaml" | "compose.yml" => {
            Some((I::Container, K::Config))
        }
        ".gitignore" | ".gitattributes" | ".gitmodules" | ".gitkeep" => {
            Some((I::GitBranch, K::Other))
        }
        "makefile" | "justfile" | "procfile" => Some((I::FileTerminal, K::Shell)),
        _ => None,
    };
    if let Some(found) = by_name {
        return found;
    }
    if name.starts_with("requirements") && name.ends_with(".txt") {
        return (I::Package, K::Config);
    }
    if name.starts_with("dockerfile") || name.starts_with("docker-compose") {
        return (I::Container, K::Config);
    }
    if name.starts_with("readme") {
        return (I::BookOpen, K::Doc);
    }
    if name.starts_with("license") || name.starts_with("licence") || name == "copying" {
        return (I::ScrollText, K::Doc);
    }
    if name == ".env" || name.starts_with(".env.") {
        return (I::FileKey, K::Config);
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    match ext {
        "py" | "pyi" | "pyw" | "pyx" | "pxd" => (I::FileCode, K::Python),
        "ipynb" => (I::Notebook, K::Python),
        "pyc" | "pyo" | "pyd" | "so" | "dll" | "dylib" | "exe" | "bin" | "o" => {
            (I::Binary, K::Other)
        }
        "toml" | "ini" | "cfg" | "conf" | "yaml" | "yml" | "properties" => (I::FileCog, K::Config),
        "json" | "jsonc" | "json5" | "jsonl" | "ndjson" => (I::FileBraces, K::Data),
        "csv" | "tsv" | "xls" | "xlsx" | "ods" | "parquet" => (I::FileSpreadsheet, K::Data),
        "sqlite" | "sqlite3" | "db" | "sql" => (I::Database, K::Data),
        "pkl" | "pickle" | "npy" | "npz" | "h5" | "hdf5" => (I::FileDigit, K::Data),
        "md" | "markdown" | "rst" | "txt" | "adoc" | "pdf" | "rtf" => (I::FileText, K::Doc),
        "log" => (I::ScrollText, K::Other),
        "diff" | "patch" => (I::FileDiff, K::Other),
        "html" | "htm" | "xml" | "xhtml" | "jinja" | "jinja2" | "j2" | "vue" | "svelte" => {
            (I::CodeXml, K::Web)
        }
        "css" | "scss" | "sass" | "less" => (I::Palette, K::Web),
        "js" | "mjs" | "cjs" | "ts" | "jsx" | "tsx" => (I::FileCode, K::Web),
        "sh" | "bash" | "zsh" | "fish" | "ps1" | "bat" | "cmd" => (I::FileTerminal, K::Shell),
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "ico" | "bmp" | "tiff" => {
            (I::FileImage, K::Media)
        }
        "mp3" | "wav" | "flac" | "ogg" | "m4a" => (I::FileMusic, K::Media),
        "mp4" | "mov" | "webm" | "mkv" | "avi" => (I::FileVideoCamera, K::Media),
        "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "whl" | "egg" | "rar" => {
            (I::FileArchive, K::Other)
        }
        "lock" => (I::FileLock, K::Other),
        "pem" | "key" | "crt" | "cer" | "p12" | "pfx" => (I::FileKey, K::Other),
        "rs" | "c" | "h" | "cpp" | "hpp" | "cc" | "go" | "java" | "kt" | "rb" | "php" | "cs"
        | "swift" | "lua" | "r" | "jl" | "zig" => (I::FileCode, K::Other),
        _ => (I::File, K::Other),
    }
}

/// Icon for a file that is not marked by a test status; files with tests
/// get the test icon and color.
pub fn file_icon(path: &Path, has_tests: bool, c: &ThemeColors) -> Icon {
    if has_tests {
        return Icon::new(ExtraIcon::FlaskConical).text_color(c.icon_test);
    }
    let (icon, kind) = file_type(path);
    Icon::new(icon).text_color(kind.color(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(name: &str) -> (ExtraIcon, FileKind) {
        file_type(Path::new("/p").join(name).as_path())
    }

    #[test]
    fn names_win_over_extensions() {
        assert_eq!(
            kind("pyproject.toml"),
            (ExtraIcon::FileCog, FileKind::Config)
        );
        assert_eq!(kind("conftest.py").1, FileKind::Test);
        assert_eq!(kind("requirements-dev.txt").0, ExtraIcon::Package);
        assert_eq!(kind("README.md").0, ExtraIcon::BookOpen);
        assert_eq!(kind("Dockerfile.prod").0, ExtraIcon::Container);
        assert_eq!(kind(".env.local").0, ExtraIcon::FileKey);
    }

    #[test]
    fn extensions() {
        assert_eq!(kind("x.py"), (ExtraIcon::FileCode, FileKind::Python));
        assert_eq!(kind("DATA.JSON").0, ExtraIcon::FileBraces);
        assert_eq!(kind("a.tar.gz").0, ExtraIcon::FileArchive);
        assert_eq!(kind("noext"), (ExtraIcon::File, FileKind::Other));
    }
}
