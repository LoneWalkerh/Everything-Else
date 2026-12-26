use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CheckMenuItem, CheckMenuRadioItem, CreateMenu, CreatePopupMenu,
    DestroyMenu, SetMenu, HMENU, MF_BYCOMMAND, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED,
};

use crate::config::{AppConfig, SearchFilter, SortColumn};

pub const ID_FILE_NEW_WINDOW: u16 = 1001;
pub const ID_FILE_OPEN: u16 = 1002;
pub const ID_FILE_OPEN_PATH: u16 = 1003;
pub const ID_FILE_COPY_FULL_PATH: u16 = 1004;
pub const ID_FILE_COPY_NAME: u16 = 1005;
pub const ID_FILE_PROPERTIES: u16 = 1006;
pub const ID_FILE_DELETE: u16 = 1007;
pub const ID_FILE_EXPORT_CSV: u16 = 1008;
pub const ID_FILE_CLOSE: u16 = 1009;
pub const ID_FILE_EXIT: u16 = 1010;

pub const ID_EDIT_CUT: u16 = 1101;
pub const ID_EDIT_COPY: u16 = 1102;
pub const ID_EDIT_PASTE: u16 = 1103;
pub const ID_EDIT_SELECT_ALL: u16 = 1104;
pub const ID_EDIT_INVERT_SEL: u16 = 1105;

pub const ID_VIEW_STATUS_BAR: u16 = 1201;
pub const ID_VIEW_TYPE_COL: u16 = 1202;
pub const ID_VIEW_LIGHT_MODE: u16 = 1203;
pub const ID_VIEW_DARK_MODE: u16 = 1204;
pub const ID_VIEW_SORT_NAME: u16 = 1210;
pub const ID_VIEW_SORT_PATH: u16 = 1211;
pub const ID_VIEW_SORT_SIZE: u16 = 1212;
pub const ID_VIEW_SORT_TYPE: u16 = 1213;
pub const ID_VIEW_SORT_DATE: u16 = 1214;
pub const ID_VIEW_SORT_ASC: u16 = 1215;
pub const ID_VIEW_SORT_DESC: u16 = 1216;
pub const ID_VIEW_REFRESH: u16 = 1220;

pub const ID_SEARCH_MATCH_CASE: u16 = 1301;
pub const ID_SEARCH_MATCH_WHOLE_WORD: u16 = 1302;
pub const ID_SEARCH_MATCH_PATH: u16 = 1303;
pub const ID_SEARCH_REGEX: u16 = 1304;
pub const ID_SEARCH_FILTER_EVERYTHING: u16 = 1310;
pub const ID_SEARCH_FILTER_AUDIO: u16 = 1311;
pub const ID_SEARCH_FILTER_COMPRESSED: u16 = 1312;
pub const ID_SEARCH_FILTER_DOCUMENT: u16 = 1313;
pub const ID_SEARCH_FILTER_EXECUTABLE: u16 = 1314;
pub const ID_SEARCH_FILTER_FOLDER: u16 = 1315;
pub const ID_SEARCH_FILTER_PICTURE: u16 = 1316;
pub const ID_SEARCH_FILTER_VIDEO: u16 = 1317;

pub const ID_BOOKMARK_ADD: u16 = 1400;
pub const ID_BOOKMARK_BASE: u16 = 1410; // 1410..1499

pub const ID_TOOLS_REBUILD_INDEX: u16 = 1501;
pub const ID_TOOLS_SYNTAX: u16 = 1502;

pub const ID_HELP_SYNTAX: u16 = 1601;
pub const ID_HELP_ABOUT: u16 = 1602;

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn add_item(menu: HMENU, id: u16, label: &str) {
    let w = to_wide(label);
    let _ = AppendMenuW(menu, MF_STRING, id as usize, PCWSTR(w.as_ptr()));
}

unsafe fn add_sep(menu: HMENU) {
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
}

unsafe fn add_popup(parent: HMENU, sub: HMENU, label: &str) {
    let w = to_wide(label);
    let _ = AppendMenuW(parent, MF_POPUP, sub.0 as usize, PCWSTR(w.as_ptr()));
}

pub fn build_main_menu(hwnd: HWND, cfg: &AppConfig) -> HMENU {
    unsafe {
        let bar = CreateMenu().unwrap();

        // File
        let file = CreatePopupMenu().unwrap();
        add_item(file, ID_FILE_NEW_WINDOW, "New Search Window\tCtrl+N");
        add_sep(file);
        add_item(file, ID_FILE_OPEN, "Open\tEnter");
        add_item(file, ID_FILE_OPEN_PATH, "Open Path\tCtrl+Enter");
        add_item(file, ID_FILE_COPY_FULL_PATH, "Copy Full Name to Clipboard\tCtrl+Shift+C");
        add_item(file, ID_FILE_COPY_NAME, "Copy Name to Clipboard");
        add_sep(file);
        add_item(file, ID_FILE_EXPORT_CSV, "Export Results (CSV)...");
        add_item(file, ID_FILE_PROPERTIES, "Properties\tAlt+Enter");
        add_item(file, ID_FILE_DELETE, "Delete\tDel");
        add_sep(file);
        add_item(file, ID_FILE_CLOSE, "Close\tCtrl+W");
        add_item(file, ID_FILE_EXIT, "E&xit\tAlt+F4");
        add_popup(bar, file, "&File");

        // Edit
        let edit = CreatePopupMenu().unwrap();
        add_item(edit, ID_EDIT_CUT, "Cu&t\tCtrl+X");
        add_item(edit, ID_EDIT_COPY, "&Copy\tCtrl+C");
        add_item(edit, ID_EDIT_PASTE, "&Paste\tCtrl+V");
        add_sep(edit);
        add_item(edit, ID_EDIT_SELECT_ALL, "Select &All\tCtrl+A");
        add_item(edit, ID_EDIT_INVERT_SEL, "&Invert Selection");
        add_popup(bar, edit, "&Edit");

        // View
        let view = CreatePopupMenu().unwrap();
        add_item(view, ID_VIEW_STATUS_BAR, "Status &Bar");
        add_item(view, ID_VIEW_TYPE_COL, "Show &Type Column");
        add_sep(view);
        add_item(view, ID_VIEW_LIGHT_MODE, "&Light Mode");
        add_item(view, ID_VIEW_DARK_MODE, "&Dark Mode\tCtrl+D");
        add_sep(view);
        let sort_sub = CreatePopupMenu().unwrap();
        add_item(sort_sub, ID_VIEW_SORT_NAME, "Name");
        add_item(sort_sub, ID_VIEW_SORT_PATH, "Path");
        add_item(sort_sub, ID_VIEW_SORT_SIZE, "Size");
        add_item(sort_sub, ID_VIEW_SORT_TYPE, "Type");
        add_item(sort_sub, ID_VIEW_SORT_DATE, "Date Modified");
        add_sep(sort_sub);
        add_item(sort_sub, ID_VIEW_SORT_ASC, "Ascending");
        add_item(sort_sub, ID_VIEW_SORT_DESC, "Descending");
        add_popup(view, sort_sub, "&Sort By");
        add_sep(view);
        add_item(view, ID_VIEW_REFRESH, "&Refresh\tF5");
        add_popup(bar, view, "&View");

        // Search
        let search = CreatePopupMenu().unwrap();
        add_item(search, ID_SEARCH_MATCH_CASE, "Match &Case\tCtrl+I");
        add_item(search, ID_SEARCH_MATCH_WHOLE_WORD, "Match &Whole Word\tCtrl+B");
        add_item(search, ID_SEARCH_MATCH_PATH, "Match &Path\tCtrl+U");
        add_item(search, ID_SEARCH_REGEX, "Enable &Regex\tCtrl+R");
        add_sep(search);
        add_item(search, ID_SEARCH_FILTER_EVERYTHING, "Everything");
        add_item(search, ID_SEARCH_FILTER_AUDIO, "Audio");
        add_item(search, ID_SEARCH_FILTER_COMPRESSED, "Compressed");
        add_item(search, ID_SEARCH_FILTER_DOCUMENT, "Document");
        add_item(search, ID_SEARCH_FILTER_EXECUTABLE, "Executable");
        add_item(search, ID_SEARCH_FILTER_FOLDER, "Folder");
        add_item(search, ID_SEARCH_FILTER_PICTURE, "Picture");
        add_item(search, ID_SEARCH_FILTER_VIDEO, "Video");
        add_popup(bar, search, "&Search");

        // Bookmarks
        let bookmarks = CreatePopupMenu().unwrap();
        add_item(bookmarks, ID_BOOKMARK_ADD, "&Add Current Search to Bookmarks...");
        if !cfg.bookmarks.is_empty() {
            add_sep(bookmarks);
            for (i, bm) in cfg.bookmarks.iter().take(40).enumerate() {
                add_item(bookmarks, ID_BOOKMARK_BASE + i as u16, &bm.name);
            }
        }
        add_popup(bar, bookmarks, "&Bookmarks");

        // Tools
        let tools = CreatePopupMenu().unwrap();
        add_item(tools, ID_TOOLS_REBUILD_INDEX, "&Rebuild Index\tCtrl+F5");
        add_item(tools, ID_TOOLS_SYNTAX, "Search &Syntax...");
        add_popup(bar, tools, "&Tools");

        // Help
        let help = CreatePopupMenu().unwrap();
        add_item(help, ID_HELP_SYNTAX, "&Search Syntax");
        add_sep(help);
        add_item(help, ID_HELP_ABOUT, "&About Everything Else...");
        add_popup(bar, help, "&Help");

        let _ = SetMenu(hwnd, bar);
        sync_menu_checks(bar, cfg);
        bar
    }
}

pub fn sync_menu_checks(menu: HMENU, cfg: &AppConfig) {
    unsafe {
        let chk = |id: u16, on: bool| {
            let flag = if on { MF_CHECKED.0 } else { MF_UNCHECKED.0 };
            CheckMenuItem(menu, id as u32, MF_BYCOMMAND.0 | flag);
        };
        chk(ID_VIEW_STATUS_BAR, cfg.show_status_bar);
        chk(ID_VIEW_TYPE_COL, cfg.show_type_column);
        chk(ID_SEARCH_MATCH_CASE, cfg.match_case);
        chk(ID_SEARCH_MATCH_WHOLE_WORD, cfg.match_whole_word);
        chk(ID_SEARCH_MATCH_PATH, cfg.match_path);
        chk(ID_SEARCH_REGEX, cfg.use_regex);

        let theme_id = if cfg.dark_mode {
            ID_VIEW_DARK_MODE
        } else {
            ID_VIEW_LIGHT_MODE
        };
        let _ = CheckMenuRadioItem(
            menu,
            ID_VIEW_LIGHT_MODE as u32,
            ID_VIEW_DARK_MODE as u32,
            theme_id as u32,
            MF_BYCOMMAND.0,
        );

        let sort_id = match cfg.sort_column {
            SortColumn::Name => ID_VIEW_SORT_NAME,
            SortColumn::Path => ID_VIEW_SORT_PATH,
            SortColumn::Size => ID_VIEW_SORT_SIZE,
            SortColumn::Type => ID_VIEW_SORT_TYPE,
            SortColumn::DateModified => ID_VIEW_SORT_DATE,
        };
        let _ = CheckMenuRadioItem(
            menu,
            ID_VIEW_SORT_NAME as u32,
            ID_VIEW_SORT_DATE as u32,
            sort_id as u32,
            MF_BYCOMMAND.0,
        );

        let dir_id = if cfg.sort_ascending {
            ID_VIEW_SORT_ASC
        } else {
            ID_VIEW_SORT_DESC
        };
        let _ = CheckMenuRadioItem(
            menu,
            ID_VIEW_SORT_ASC as u32,
            ID_VIEW_SORT_DESC as u32,
            dir_id as u32,
            MF_BYCOMMAND.0,
        );

        let filter_id = match cfg.filter {
            SearchFilter::Everything => ID_SEARCH_FILTER_EVERYTHING,
            SearchFilter::Audio => ID_SEARCH_FILTER_AUDIO,
            SearchFilter::Compressed => ID_SEARCH_FILTER_COMPRESSED,
            SearchFilter::Document => ID_SEARCH_FILTER_DOCUMENT,
            SearchFilter::Executable => ID_SEARCH_FILTER_EXECUTABLE,
            SearchFilter::Folder => ID_SEARCH_FILTER_FOLDER,
            SearchFilter::Picture => ID_SEARCH_FILTER_PICTURE,
            SearchFilter::Video => ID_SEARCH_FILTER_VIDEO,
        };
        let _ = CheckMenuRadioItem(
            menu,
            ID_SEARCH_FILTER_EVERYTHING as u32,
            ID_SEARCH_FILTER_VIDEO as u32,
            filter_id as u32,
            MF_BYCOMMAND.0,
        );
    }
}

pub fn build_context_menu() -> HMENU {
    unsafe {
        let m = CreatePopupMenu().unwrap();
        add_item(m, ID_FILE_OPEN, "&Open");
        add_item(m, ID_FILE_OPEN_PATH, "Open &Path");
        add_sep(m);
        add_item(m, ID_FILE_COPY_FULL_PATH, "Copy &Full Name to Clipboard");
        add_item(m, ID_FILE_COPY_NAME, "Copy &Name to Clipboard");
        add_sep(m);
        add_item(m, ID_FILE_DELETE, "&Delete");
        add_item(m, ID_FILE_PROPERTIES, "P&roperties");
        m
    }
}

pub fn destroy_menu(menu: HMENU) {
    unsafe {
        let _ = DestroyMenu(menu);
    }
}
