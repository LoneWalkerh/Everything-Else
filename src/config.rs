use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortColumn {
    Name,
    Path,
    Size,
    Type,
    DateModified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SearchFilter {
    Everything,
    Audio,
    Compressed,
    Document,
    Executable,
    Folder,
    Picture,
    Video,
}

impl SearchFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::Everything => "Everything",
            Self::Audio => "Audio",
            Self::Compressed => "Compressed",
            Self::Document => "Document",
            Self::Executable => "Executable",
            Self::Folder => "Folder",
            Self::Picture => "Picture",
            Self::Video => "Video",
        }
    }

    pub fn matches_ext(self, ext_lower: &str, is_dir: bool) -> bool {
        match self {
            Self::Everything => true,
            Self::Folder => is_dir,
            Self::Audio => !is_dir && matches!(ext_lower, "mp3" | "wav" | "flac" | "aac" | "ogg" | "wma" | "m4a" | "opus" | "mid" | "midi"),
            Self::Compressed => !is_dir && matches!(ext_lower, "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" | "cab" | "iso"),
            Self::Document => !is_dir && matches!(ext_lower, "txt" | "md" | "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "rtf" | "csv" | "json" | "xml" | "html" | "htm" | "log"),
            Self::Executable => !is_dir && matches!(ext_lower, "exe" | "msi" | "bat" | "cmd" | "ps1" | "com" | "scr" | "dll" | "sys"),
            Self::Picture => !is_dir && matches!(ext_lower, "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico" | "tif" | "tiff" | "heic" | "raw"),
            Self::Video => !is_dir && matches!(ext_lower, "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub name: String,
    pub query: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub window_x: i32,
    pub window_y: i32,
    pub window_width: i32,
    pub window_height: i32,
    pub maximized: bool,
    pub col_name_width: i32,
    pub col_path_width: i32,
    pub col_size_width: i32,
    pub col_date_width: i32,
    pub col_type_width: i32,
    pub show_type_column: bool,
    pub sort_column: SortColumn,
    pub sort_ascending: bool,
    pub match_case: bool,
    pub match_whole_word: bool,
    pub match_path: bool,
    pub use_regex: bool,
    pub filter: SearchFilter,
    pub dark_mode: bool,
    pub show_status_bar: bool,
    pub last_query: String,
    pub bookmarks: Vec<Bookmark>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            window_x: 120,
            window_y: 80,
            window_width: 900,
            window_height: 700,
            maximized: false,
            col_name_width: 280,
            col_path_width: 310,
            col_size_width: 95,
            col_date_width: 155,
            col_type_width: 110,
            show_type_column: false,
            sort_column: SortColumn::Name,
            sort_ascending: true,
            match_case: false,
            match_whole_word: false,
            match_path: false,
            use_regex: false,
            filter: SearchFilter::Everything,
            dark_mode: false,
            show_status_bar: true,
            last_query: String::new(),
            bookmarks: vec![
                Bookmark { name: "Recent Rust Files".into(), query: "ext:rs;toml".into() },
                Bookmark { name: "Large Files (>100 MB)".into(), query: "size:>100mb".into() },
                Bookmark { name: "Folders Only".into(), query: "folder:".into() },
            ],
        }
    }
}

pub fn app_data_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("LOCALAPPDATA") {
        let p = PathBuf::from(appdata).join("NE Tech").join("Everything Else");
        let _ = fs::create_dir_all(&p);
        return p;
    }
    PathBuf::from(".")
}

pub fn settings_path() -> PathBuf {
    app_data_dir().join("settings.json")
}

pub fn index_cache_path() -> PathBuf {
    app_data_dir().join("index.bin")
}

impl AppConfig {
    pub fn load() -> Self {
        let path = settings_path();
        if let Ok(data) = fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<AppConfig>(&data) {
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let path = settings_path();
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}
