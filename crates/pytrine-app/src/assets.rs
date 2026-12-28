//! Asset source: gpui-kit's default component icons plus the extra Lucide
//! icons Pytrine needs.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

gpui_kit::assets::icon_assets!(
    ExtraIcons,
    [
        FileCode,
        FlaskConical,
        Info,
        CircleDashed,
        CircleSlash,
        CirclePlay,
        RotateCcw,
        ChevronsDownUp,
        ListX,
        FolderCheck,
        FolderX,
        FileCheck,
        FileX,
        ClockFading,
        SquareArrowOutUpRight,
        Timer,
        GitCompareArrows,
        Keyboard,
        Binary,
        CodeXml,
        Container,
        Database,
        FileArchive,
        FileBraces,
        FileCog,
        FileDiff,
        FileDigit,
        FileImage,
        FileKey,
        FileLock,
        FileMusic,
        FileSpreadsheet,
        FileTerminal,
        FileVideoCamera,
        GitBranch,
        Notebook,
        Package,
        ScrollText,
        PanelLeftClose,
        ListFilter,
        Locate,
        ArrowDownWideNarrow,
        Menu,
    ]
);

/// The complete Lucide icon catalog. Icons outside gpui-component's default
/// set must also be listed in `ExtraIcons` above to be bundled.
pub use gpui_kit::assets::IconName as ExtraIcon;

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}
