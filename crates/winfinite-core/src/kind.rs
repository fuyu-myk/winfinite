use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Image,
    Video,
    Audio,
    Document,
    Code,
    Archive,
    Folder,
    App,
}

impl Kind {
    pub const ALL: [Kind; 8] = [
        Kind::Image,
        Kind::Video,
        Kind::Audio,
        Kind::Document,
        Kind::Code,
        Kind::Archive,
        Kind::Folder,
        Kind::App,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Image => "image",
            Kind::Video => "video",
            Kind::Audio => "audio",
            Kind::Document => "document",
            Kind::Code => "code",
            Kind::Archive => "archive",
            Kind::Folder => "folder",
            Kind::App => "app",
        }
    }

    pub fn from_name(name: &str) -> Option<Kind> {
        Kind::ALL
            .into_iter()
            .find(|kind| kind.name().eq_ignore_ascii_case(name))
    }

    /// Lowercase extensions without the dot. Empty for [`Kind::Folder`].
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Kind::Image => &[
                "jpg", "jpeg", "png", "gif", "bmp", "webp", "tif", "tiff", "heic", "heif", "avif",
                "svg", "ico", "psd", "xcf", "raw", "cr2", "cr3", "nef", "arw", "dng", "orf", "rw2",
                "jxl", "tga", "exr", "hdr", "ai", "eps",
            ],
            Kind::Video => &[
                "mp4", "mkv", "avi", "mov", "wmv", "webm", "m4v", "flv", "mpg", "mpeg", "m2ts",
                "mts", "3gp", "ogv", "vob",
            ],
            Kind::Audio => &[
                "mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "wma", "aif", "aiff", "alac",
                "mid", "midi", "ape", "als", "alc", "flp",
            ],
            Kind::Document => &[
                "pdf", "doc", "docx", "docm", "xls", "xlsx", "xlsm", "ppt", "pptx", "pptm", "odt",
                "ods", "odp", "rtf", "txt", "md", "epub", "mobi", "csv", "tsv", "tex", "pages",
                "numbers", "key", "one", "xps", "djvu", "log",
            ],
            Kind::Code => &[
                "rs", "c", "h", "cc", "cpp", "cxx", "hpp", "cs", "java", "kt", "kts", "go", "py",
                "pyi", "js", "mjs", "cjs", "jsx", "tsx", "ts", "rb", "php", "swift", "m", "mm",
                "scala", "lua", "pl", "r", "jl", "dart", "zig", "hs", "ml", "fs", "ex", "exs",
                "erl", "clj", "sh", "bash", "zsh", "fish", "ps1", "psm1", "bat", "cmd", "sql",
                "html", "htm", "css", "scss", "sass", "less", "vue", "svelte", "json", "yaml",
                "yml", "toml", "xml", "ini", "ipynb", "gradle", "cmake", "asm", "s", "wgsl",
                "glsl", "hlsl", "proto",
            ],
            Kind::Archive => &[
                "zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "xz", "zst", "lz", "lz4", "cab",
                "iso", "img", "vhd", "vhdx", "jar", "war", "deb", "rpm",
            ],
            Kind::Folder => &[],
            Kind::App => &[
                "exe",
                "msi",
                "lnk",
                "appref-ms",
                "msix",
                "msixbundle",
                "appx",
                "com",
            ],
        }
    }

    /// The first matching kind for a lowercase extension.
    pub fn from_extension(ext: &str) -> Option<Kind> {
        Kind::ALL
            .into_iter()
            .find(|kind| kind.extensions().contains(&ext))
    }
}
