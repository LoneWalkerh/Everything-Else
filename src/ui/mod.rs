pub mod actions;
pub mod icons;
pub mod menu;
pub mod theme;

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use chrono::Local;
use crossbeam_channel::{unbounded, Sender};
use parking_lot::RwLock;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, FillRect, SelectObject,
    SetBkMode, SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE,
    DT_VCENTER, FF_SWISS, FW_BOLD, FW_NORMAL, HBRUSH, HDC, HFONT, OUT_DEFAULT_PRECIS,
    TRANSPARENT,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, LVCOLUMNW, ImageList_Draw, InitCommonControlsEx, ICC_LISTVIEW_CLASSES, ICC_BAR_CLASSES,
    INITCOMMONCONTROLSEX, LVCF_FMT, LVCF_TEXT, LVCF_WIDTH, LVCFMT_LEFT, LVCFMT_RIGHT,
    LVIF_TEXT, LVITEMW, LVIS_FOCUSED, LVIS_SELECTED, LVM_DELETECOLUMN, LVM_GETITEMSTATE,
    LVM_GETNEXTITEM, LVM_GETSELECTEDCOUNT, LVM_GETSUBITEMRECT, LVM_INSERTCOLUMNW,
    LVM_SETBKCOLOR, LVM_SETEXTENDEDLISTVIEWSTYLE, LVM_SETIMAGELIST, LVM_SETITEMCOUNT,
    LVM_SETITEMSTATE, LVM_SETTEXTBKCOLOR, LVM_SETTEXTCOLOR, LVS_EX_DOUBLEBUFFER,
    LVS_EX_FULLROWSELECT, LVS_OWNERDATA, LVS_REPORT, LVS_SHOWSELALWAYS, LVSIL_SMALL,
    LVNI_SELECTED, LVN_COLUMNCLICK, LVN_GETDISPINFOW, LVN_ITEMCHANGED, LVN_ODSTATECHANGED,
    NMLISTVIEW, NMLVCUSTOMDRAW, NMLVDISPINFOW, NMHDR, NM_DBLCLK, NM_RCLICK, NM_RETURN,
    STATUSCLASSNAMEW, WC_LISTVIEWW, HDF_SORTDOWN, HDF_SORTUP, HDITEMW, HDI_FORMAT,
    HDM_GETITEMW, HDM_SETITEMW, LVM_GETHEADER, LVM_GETCOLUMNWIDTH,
    HEADER_CONTROL_FORMAT_FLAGS, LIST_VIEW_ITEM_STATE_FLAGS, NMCUSTOMDRAW_DRAW_STAGE,
    CDDS_ITEMPREPAINT, CDDS_PREPAINT, CDDS_SUBITEM, CDRF_DODEFAULT, CDRF_NOTIFYITEMDRAW,
    CDRF_NOTIFYSUBITEMDRAW, CDRF_SKIPDEFAULT, ILD_TRANSPARENT, SB_SETTEXTW, SBARS_SIZEGRIP,
    LVSICF_NOINVALIDATEALL, LVSICF_NOSCROLL,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetFocus, VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_F5, VK_MENU,
    VK_RETURN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetClientRect, GetMessageW, GetWindowPlacement, GetWindowTextW,
    LoadCursorW, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassW, SendMessageW,
    SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, TrackPopupMenu,
    TranslateMessage, CS_HREDRAW, CS_VREDRAW, ES_AUTOHSCROLL, GWLP_WNDPROC,
    HMENU, IDC_ARROW, MB_ICONINFORMATION, MB_OK, MSG,
    SW_MAXIMIZE, SW_SHOW, SWP_NOZORDER, TPM_RIGHTBUTTON, WM_APP, WM_CHAR, WM_CLOSE,
    WM_COMMAND, WM_CREATE, WM_CTLCOLOREDIT, WM_DESTROY, WM_ERASEBKGND, WM_GETFONT,
    WM_KEYDOWN, WM_NOTIFY, WM_PAINT, WM_SETFONT, WM_SETREDRAW, WM_SIZE, WNDCLASSW, WNDPROC,
    WM_DRAWITEM, BS_OWNERDRAW,
    WS_CHILD, WS_CLIPCHILDREN, WS_EX_CLIENTEDGE, WS_OVERLAPPEDWINDOW,
    WS_TABSTOP, WS_VISIBLE, WS_VSCROLL, WINDOWPLACEMENT, SW_SHOWNORMAL,
};

use crate::config::{AppConfig, Bookmark, SearchFilter, SortColumn};
use crate::index::scanner::{enumerate_local_drives, scan_all_drives};
use crate::index::FileIndex;
use crate::search::{execute_search_set, find_highlight_ranges, ResultSet, SearchOptions};
use crate::watcher::{start_filesystem_watcher, WatcherMsg};

use self::actions::{
    copy_text_to_clipboard, delete_to_recycle_bin, open_containing_folder, open_file,
    show_properties,
};
use self::icons::{create_app_icon, ShellIconCache};
use self::menu::*;
use self::theme::{apply_dwm_dark_mode, theme_for};

const WM_UAHDRAWMENU: u32 = 0x0091;
const WM_UAHDRAWMENUITEM: u32 = 0x0092;

#[repr(C)]
struct UahMenu {
    hmenu: HMENU,
    hdc: HDC,
    dw_flags: u32,
}

#[repr(C)]
struct UahMenuItemMetrics {
    rgsize_bar: [u32; 4],
    rgsize_popup: [u32; 4],
}

#[repr(C)]
struct UahMenuItem {
    i_position: i32,
    umim: UahMenuItemMetrics,
}

#[repr(C)]
struct UahDrawMenuItem {
    dis: DRAWITEMSTRUCT,
    um: UahMenu,
    umi: UahMenuItem,
}

#[link(name = "uxtheme")]
extern "system" {
    fn SetWindowTheme(hwnd: HWND, psz_sub_app_name: PCWSTR, psz_sub_id_list: PCWSTR) -> i32;
}

const WM_APP_INDEX_PROGRESS: u32 = WM_APP + 1;
const WM_APP_INDEX_DONE: u32 = WM_APP + 2;
const WM_APP_SEARCH_DONE: u32 = WM_APP + 3;
const WM_APP_FS_CHANGED: u32 = WM_APP + 4;

const IDC_SEARCH_EDIT: isize = 101;
const IDC_RESULTS_LIST: isize = 102;
const IDC_STATUS_BAR: isize = 103;
const IDC_BTN_ALL: isize = 201;
const IDC_BTN_FOLDERS: isize = 202;
const IDC_BTN_DOCS: isize = 203;
const IDC_BTN_MEDIA: isize = 204;
const IDC_BTN_APPS: isize = 205;
const IDC_BTN_THEME: isize = 206;

struct SearchJob {
    query: String,
    opts: SearchOptions,
    gen_id: u64,
}

struct SearchResultPayload {
    gen_id: u64,
    results: ResultSet,
    highlight_terms: Vec<String>,
    match_case: bool,
    elapsed_ms: u128,
}

struct AppState {
    hwnd: HWND,
    hwnd_edit: HWND,
    hwnd_list: HWND,
    hwnd_status: HWND,
    hwnd_btn_all: HWND,
    hwnd_btn_folders: HWND,
    hwnd_btn_docs: HWND,
    hwnd_btn_media: HWND,
    hwnd_btn_apps: HWND,
    hwnd_btn_theme: HWND,
    menu: HMENU,
    font_normal: HFONT,
    font_bold: HFONT,
    edit_brush: HBRUSH,
    bg_brush: HBRUSH,
    row_brush_even: HBRUSH,
    row_brush_odd: HBRUSH,
    row_brush_sel: HBRUSH,
    orig_edit_proc: WNDPROC,
    orig_list_proc: WNDPROC,

    config: AppConfig,
    index: Arc<RwLock<FileIndex>>,
    results: ResultSet,
    highlight_terms: Vec<String>,
    highlight_match_case: bool,

    search_gen: Arc<AtomicU64>,
    search_tx: Sender<SearchJob>,
    pending_search_result: Arc<parking_lot::Mutex<Option<SearchResultPayload>>>,

    is_indexing: bool,
    indexed_progress: Arc<AtomicUsize>,
    scan_cancel: Arc<AtomicBool>,
    icon_cache: ShellIconCache,
    last_search_ms: u128,
    status_text: String,
}

thread_local! {
    static STATE_PTR: Cell<*mut AppState> = const { Cell::new(std::ptr::null_mut()) };
    static ORIG_EDIT_PROC: Cell<WNDPROC> = const { Cell::new(None) };
    static ORIG_LIST_PROC: Cell<WNDPROC> = const { Cell::new(None) };
    static ORIG_STATUS_PROC: Cell<WNDPROC> = const { Cell::new(None) };
    static ORIG_HEADER_PROC: Cell<WNDPROC> = const { Cell::new(None) };
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn with_state<R>(f: impl FnOnce(&mut AppState) -> R) -> Option<R> {
    let ptr = STATE_PTR.with(|c| c.get());
    if ptr.is_null() {
        None
    } else {
        Some(f(unsafe { &mut *ptr }))
    }
}

pub fn run_app() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES | ICC_BAR_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);
    }

    let config = AppConfig::load();
    let index = Arc::new(RwLock::new(FileIndex::new()));

    // Try loading cached index immediately for instant startup
    let had_cache = {
        let mut idx = index.write();
        let ok = idx.load_from_cache().is_ok();
        if ok {
            idx.shrink_after_load();
            trim_working_set();
        }
        ok
    };

    let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None).unwrap().into() };
    let icon_large = create_app_icon(32);
    let icon_small = create_app_icon(16);

    let class_name = w!("EverythingElseMainWindow");
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(main_wnd_proc),
        hInstance: hinstance,
        hIcon: icon_large,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }

    let title_wide = to_wide("Everything Else");
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            class_name,
            PCWSTR(title_wide.as_ptr()),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            config.window_x,
            config.window_y,
            config.window_width.max(480),
            config.window_height.max(320),
            None,
            None,
            hinstance,
            None,
        )
        .expect("Failed to create main window")
    };

    // Set small icon too
    unsafe {
        SendMessageW(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::WM_SETICON,
            WPARAM(0),
            LPARAM(icon_small.0 as isize),
        );
    }

    // Spawn search worker thread
    let (search_tx, search_rx) = unbounded::<SearchJob>();
    let search_gen = Arc::new(AtomicU64::new(0));
    let pending_search_result = Arc::new(parking_lot::Mutex::new(None));
    {
        let idx_arc = Arc::clone(&index);
        let gen_arc = Arc::clone(&search_gen);
        let pending_arc = Arc::clone(&pending_search_result);
        let hwnd_raw = hwnd.0 as isize;
        std::thread::Builder::new()
            .name("ee-search-worker".into())
            .spawn(move || {
                let target_hwnd = HWND(hwnd_raw as *mut _);
                while let Ok(mut job) = search_rx.recv() {
                    // Drain queued jobs so we always run the latest keystroke
                    while let Ok(newer) = search_rx.try_recv() {
                        job = newer;
                    }
                    let start = Instant::now();
                    let guard = idx_arc.read();
                    if let Some((results, parsed)) =
                        execute_search_set(&guard, &job.query, &job.opts, &gen_arc, job.gen_id)
                    {
                        let elapsed_ms = start.elapsed().as_millis();
                        *pending_arc.lock() = Some(SearchResultPayload {
                            gen_id: job.gen_id,
                            results,
                            highlight_terms: parsed.highlight_terms,
                            match_case: parsed.match_case,
                            elapsed_ms,
                        });
                        unsafe {
                            let _ = PostMessageW(target_hwnd, WM_APP_SEARCH_DONE, WPARAM(0), LPARAM(0));
                        }
                    }
                }
            })
            .ok();
    }

    let indexed_progress = Arc::new(AtomicUsize::new(0));
    let scan_cancel = Arc::new(AtomicBool::new(false));

    init_state(
        hwnd,
        hinstance,
        config,
        Arc::clone(&index),
        search_gen,
        search_tx,
        pending_search_result,
        Arc::clone(&indexed_progress),
        Arc::clone(&scan_cancel),
    );

    unsafe {
        let show_cmd = with_state(|s| if s.config.maximized { SW_MAXIMIZE } else { SW_SHOW })
            .unwrap_or(SW_SHOW);
        let _ = ShowWindow(hwnd, show_cmd);
    }

    // Trigger initial search immediately if cache was loaded
    if had_cache {
        with_state(|s| {
            s.is_indexing = false;
            s.trigger_search();
        });
        start_watcher_only(hwnd, Arc::clone(&index));
    } else {
        // Initial scan on first launch
        start_background_scan(hwnd, Arc::clone(&index), indexed_progress, scan_cancel, true, true);
    }

    // Message loop
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn init_state(
    hwnd: HWND,
    hinstance: HINSTANCE,
    config: AppConfig,
    index: Arc<RwLock<FileIndex>>,
    search_gen: Arc<AtomicU64>,
    search_tx: Sender<SearchJob>,
    pending_search_result: Arc<parking_lot::Mutex<Option<SearchResultPayload>>>,
    indexed_progress: Arc<AtomicUsize>,
    scan_cancel: Arc<AtomicBool>,
) {
    unsafe {
        let font_normal = CreateFontW(
            -12,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
            w!("Segoe UI"),
        );
        let font_bold = CreateFontW(
            -12,
            0,
            0,
            0,
            FW_BOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
            w!("Segoe UI"),
        );

        let menu = build_main_menu(hwnd, &config);

        let hwnd_edit = CreateWindowExW(
            WS_EX_CLIENTEDGE,
            w!("EDIT"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            0,
            0,
            100,
            26,
            hwnd,
            HMENU(IDC_SEARCH_EDIT as *mut _),
            hinstance,
            None,
        )
        .unwrap();

        let make_btn = |id: isize, label: &str| -> HWND {
            let wlabel = to_wide(label);
            CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                PCWSTR(wlabel.as_ptr()),
                WS_CHILD | WS_VISIBLE | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_OWNERDRAW as u32),
                0,
                0,
                64,
                22,
                hwnd,
                HMENU(id as *mut _),
                hinstance,
                None,
            )
            .unwrap()
        };

        let hwnd_btn_all = make_btn(IDC_BTN_ALL, "All");
        let hwnd_btn_folders = make_btn(IDC_BTN_FOLDERS, "Folders");
        let hwnd_btn_docs = make_btn(IDC_BTN_DOCS, "Docs");
        let hwnd_btn_media = make_btn(IDC_BTN_MEDIA, "Media");
        let hwnd_btn_apps = make_btn(IDC_BTN_APPS, "Apps");
        let hwnd_btn_theme = make_btn(IDC_BTN_THEME, if config.dark_mode { "Light" } else { "Dark" });

        let hwnd_list = CreateWindowExW(
            Default::default(),
            WC_LISTVIEWW,
            w!(""),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | WS_VSCROLL
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                    LVS_REPORT | LVS_OWNERDATA | LVS_SHOWSELALWAYS,
                ),
            0,
            24,
            100,
            100,
            hwnd,
            HMENU(IDC_RESULTS_LIST as *mut _),
            hinstance,
            None,
        )
        .unwrap();

        let hwnd_status = CreateWindowExW(
            Default::default(),
            STATUSCLASSNAMEW,
            w!(""),
            WS_CHILD
                | WS_VISIBLE
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(SBARS_SIZEGRIP),
            0,
            0,
            100,
            20,
            hwnd,
            HMENU(IDC_STATUS_BAR as *mut _),
            hinstance,
            None,
        )
        .unwrap();

        SendMessageW(hwnd_edit, WM_SETFONT, WPARAM(font_normal.0 as usize), LPARAM(1));
        SendMessageW(hwnd_list, WM_SETFONT, WPARAM(font_normal.0 as usize), LPARAM(1));
        SendMessageW(hwnd_status, WM_SETFONT, WPARAM(font_normal.0 as usize), LPARAM(1));
        for btn in [
            hwnd_btn_all,
            hwnd_btn_folders,
            hwnd_btn_docs,
            hwnd_btn_media,
            hwnd_btn_apps,
            hwnd_btn_theme,
        ] {
            SendMessageW(btn, WM_SETFONT, WPARAM(font_normal.0 as usize), LPARAM(1));
        }

        // Extended ListView styles
        SendMessageW(
            hwnd_list,
            LVM_SETEXTENDEDLISTVIEWSTYLE,
            WPARAM(0),
            LPARAM((LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as isize),
        );

        let icon_cache = ShellIconCache::new();
        if icon_cache.sys_imagelist.0 != 0 {
            SendMessageW(
                hwnd_list,
                LVM_SETIMAGELIST,
                WPARAM(LVSIL_SMALL as usize),
                LPARAM(icon_cache.sys_imagelist.0),
            );
        }

        // Subclass Edit, ListView & StatusBar
        let orig_edit_ptr = SetWindowLongPtrW(
            hwnd_edit,
            GWLP_WNDPROC,
            edit_sub_proc as *const () as usize as isize,
        );
        let orig_list_ptr = SetWindowLongPtrW(
            hwnd_list,
            GWLP_WNDPROC,
            list_sub_proc as *const () as usize as isize,
        );
        let orig_status_ptr = SetWindowLongPtrW(
            hwnd_status,
            GWLP_WNDPROC,
            status_sub_proc as *const () as usize as isize,
        );
        let orig_edit_proc: WNDPROC = std::mem::transmute(orig_edit_ptr);
        let orig_list_proc: WNDPROC = std::mem::transmute(orig_list_ptr);
        let orig_status_proc: WNDPROC = std::mem::transmute(orig_status_ptr);

        ORIG_EDIT_PROC.with(|c| c.set(orig_edit_proc));
        ORIG_LIST_PROC.with(|c| c.set(orig_list_proc));
        ORIG_STATUS_PROC.with(|c| c.set(orig_status_proc));

        let colors = theme_for(config.dark_mode);
        let edit_brush = CreateSolidBrush(colors.edit_bg);
        let bg_brush = CreateSolidBrush(colors.toolbar_bg);
        let row_brush_even = CreateSolidBrush(colors.bg);
        let row_brush_odd = CreateSolidBrush(colors.alt_bg);
        let row_brush_sel = CreateSolidBrush(colors.sel_bg);

        let st = Box::new(AppState {
            hwnd,
            hwnd_edit,
            hwnd_list,
            hwnd_status,
            hwnd_btn_all,
            hwnd_btn_folders,
            hwnd_btn_docs,
            hwnd_btn_media,
            hwnd_btn_apps,
            hwnd_btn_theme,
            menu,
            font_normal,
            font_bold,
            edit_brush,
            bg_brush,
            row_brush_even,
            row_brush_odd,
            row_brush_sel,
            orig_edit_proc,
            orig_list_proc,
            config,
            index,
            results: ResultSet::AllSequential(0),
            highlight_terms: Vec::new(),
            highlight_match_case: false,
            search_gen,
            search_tx,
            pending_search_result,
            is_indexing: true,
            indexed_progress,
            scan_cancel,
            icon_cache,
            last_search_ms: 0,
            status_text: String::from("NE Tech • Everything Else"),
        });

        let raw_ptr = Box::into_raw(st);
        STATE_PTR.with(|c| c.set(raw_ptr));

        let st_ref = &mut *raw_ptr;
        st_ref.rebuild_columns();
        st_ref.apply_theme();
        // Subclass header AFTER rebuild_columns() and SetWindowTheme() so ComCtl32 doesn't reset it
        let hwnd_hdr = HWND(SendMessageW(hwnd_list, LVM_GETHEADER, WPARAM(0), LPARAM(0)).0 as *mut _);
        if !hwnd_hdr.0.is_null() {
            let orig_hdr_ptr = SetWindowLongPtrW(
                hwnd_hdr,
                GWLP_WNDPROC,
                header_sub_proc as *const () as usize as isize,
            );
            let orig_hdr_proc: WNDPROC = std::mem::transmute(orig_hdr_ptr);
            ORIG_HEADER_PROC.with(|c| c.set(orig_hdr_proc));
        }
        st_ref.layout_children();
        let _ = SetFocus(hwnd_edit);
    }
}

fn start_watcher_only(hwnd: HWND, index: Arc<RwLock<FileIndex>>) {
    let hwnd_raw = hwnd.0 as isize;
    let drives = enumerate_local_drives();
    let (wtx, wrx) = unbounded::<WatcherMsg>();
    start_filesystem_watcher(drives, index, wtx);
    std::thread::Builder::new()
        .name("ee-watcher-bridge".into())
        .spawn(move || {
            let target_hwnd_w = HWND(hwnd_raw as *mut _);
            while let Ok(WatcherMsg::Changed) = wrx.recv() {
                unsafe {
                    let _ = PostMessageW(target_hwnd_w, WM_APP_FS_CHANGED, WPARAM(0), LPARAM(0));
                }
            }
        })
        .ok();
}

fn start_background_scan(
    hwnd: HWND,
    index: Arc<RwLock<FileIndex>>,
    progress: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
    start_watcher: bool,
    stream_to_live: bool,
) {
    progress.store(0, Ordering::Relaxed);
    cancel.store(false, Ordering::Relaxed);

    let hwnd_raw = hwnd.0 as isize;
    std::thread::Builder::new()
        .name("ee-indexer".into())
        .spawn(move || {
            let target_hwnd = HWND(hwnd_raw as *mut _);
            let drives = enumerate_local_drives();
            let (tx, rx) = unbounded();

            let progress_poller_cancel = Arc::clone(&cancel);
            let progress_clone = Arc::clone(&progress);
            let poller = std::thread::spawn(move || {
                let target_hwnd_p = HWND(hwnd_raw as *mut _);
                while !progress_poller_cancel.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(180));
                    let count = progress_clone.load(Ordering::Relaxed);
                    unsafe {
                        let _ = PostMessageW(target_hwnd_p, WM_APP_INDEX_PROGRESS, WPARAM(count), LPARAM(0));
                    }
                }
            });

            let drives_clone = drives.clone();
            let cancel_clone = Arc::clone(&cancel);
            let progress_clone2 = Arc::clone(&progress);
            let scanner_handle = std::thread::spawn(move || {
                scan_all_drives(&drives_clone, cancel_clone, progress_clone2, tx);
            });

            let mut fresh = FileIndex::new();
            while let Ok(dir) = rx.recv() {
                let dir_id = fresh.get_or_insert_dir(&dir.path);
                for item in dir.entries {
                    fresh.add_entry(dir_id, &item.name, item.size, item.modified, item.is_dir);
                }
            }
            let _ = stream_to_live;

            let _ = scanner_handle.join();
            cancel.store(true, Ordering::Relaxed);
            let _ = poller.join();

            fresh.sort_by_name_in_place();
            fresh.shrink_after_load();
            let _ = fresh.save_to_cache();
            {
                let mut guard = index.write();
                *guard = fresh;
            }
            trim_working_set();

            unsafe {
                let _ = PostMessageW(target_hwnd, WM_APP_INDEX_DONE, WPARAM(0), LPARAM(0));
            }

            if start_watcher {
                let (wtx, wrx) = unbounded::<WatcherMsg>();
                start_filesystem_watcher(drives, index, wtx);
                std::thread::spawn(move || {
                    let target_hwnd_w = HWND(hwnd_raw as *mut _);
                    while let Ok(WatcherMsg::Changed) = wrx.recv() {
                        unsafe {
                            let _ = PostMessageW(target_hwnd_w, WM_APP_FS_CHANGED, WPARAM(0), LPARAM(0));
                        }
                    }
                });
            }
        })
        .ok();
}

impl AppState {
    fn get_query_text(&self) -> String {
        unsafe {
            let mut buf = [0u16; 1024];
            let len = GetWindowTextW(self.hwnd_edit, &mut buf) as usize;
            String::from_utf16_lossy(&buf[..len])
        }
    }

    fn trigger_search(&mut self) {
        let query = self.get_query_text();
        self.config.last_query = query.clone();
        self.update_window_title(&query);

        let gen_id = self.search_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let opts = SearchOptions {
            match_case: self.config.match_case,
            match_whole_word: self.config.match_whole_word,
            match_path: self.config.match_path,
            use_regex: self.config.use_regex,
            filter: self.config.filter,
            sort_column: self.config.sort_column,
            sort_ascending: self.config.sort_ascending,
        };
        let _ = self.search_tx.send(SearchJob {
            query,
            opts,
            gen_id,
        });
    }

    fn update_window_title(&self, query: &str) {
        let title = if query.trim().is_empty() {
            "Everything Else".to_string()
        } else {
            format!("{query} - Everything Else")
        };
        let w = to_wide(&title);
        unsafe {
            let _ = SetWindowTextW(self.hwnd, PCWSTR(w.as_ptr()));
        }
    }

    fn layout_children(&self) {
        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut rc);
            let w = rc.right - rc.left;
            let h = rc.bottom - rc.top;

            let edit_h = 28;
            let bar_h = 28;
            let top_total = edit_h + bar_h + 6;
            let status_h = if self.config.show_status_bar { 22 } else { 0 };

            let _ = SetWindowPos(
                self.hwnd_edit,
                None,
                6,
                4,
                (w - 12).max(60),
                edit_h - 2,
                SWP_NOZORDER,
            );

            let btn_y = edit_h + 5;
            let mut bx = 6;
            for (btn, bw) in [
                (self.hwnd_btn_all, 44),
                (self.hwnd_btn_folders, 62),
                (self.hwnd_btn_docs, 52),
                (self.hwnd_btn_media, 56),
                (self.hwnd_btn_apps, 52),
            ] {
                let _ = SetWindowPos(btn, None, bx, btn_y, bw, 22, SWP_NOZORDER);
                bx += bw + 4;
            }
            let _ = SetWindowPos(
                self.hwnd_btn_theme,
                None,
                (w - 64).max(bx + 8),
                btn_y,
                58,
                22,
                SWP_NOZORDER,
            );

            let list_h = (h - top_total - status_h).max(40);
            let _ = SetWindowPos(
                self.hwnd_list,
                None,
                0,
                top_total,
                w,
                list_h,
                SWP_NOZORDER,
            );

            if self.config.show_status_bar {
                let _ = ShowWindow(self.hwnd_status, SW_SHOW);
                let _ = SetWindowPos(
                    self.hwnd_status,
                    None,
                    0,
                    h - status_h,
                    w,
                    status_h,
                    SWP_NOZORDER,
                );
            } else {
                let _ = ShowWindow(
                    self.hwnd_status,
                    windows::Win32::UI::WindowsAndMessaging::SW_HIDE,
                );
            }
        }
    }

    fn rebuild_columns(&mut self) {
        unsafe {
            while SendMessageW(self.hwnd_list, LVM_DELETECOLUMN, WPARAM(0), LPARAM(0)).0 != 0 {}

            let mut cols: Vec<(&str, i32, i32)> = vec![
                ("Name", self.config.col_name_width, LVCFMT_LEFT.0),
                ("Path", self.config.col_path_width, LVCFMT_LEFT.0),
                ("Size", self.config.col_size_width, LVCFMT_RIGHT.0),
                ("Date Modified", self.config.col_date_width, LVCFMT_LEFT.0),
            ];
            if self.config.show_type_column {
                cols.push(("Type", self.config.col_type_width, LVCFMT_LEFT.0));
            }

            for (i, (title, width, fmt)) in cols.iter().enumerate() {
                let mut wtitle = to_wide(title);
                let lvc = LVCOLUMNW {
                    mask: LVCF_TEXT | LVCF_WIDTH | LVCF_FMT,
                    fmt: windows::Win32::UI::Controls::LVCOLUMNW_FORMAT(*fmt),
                    cx: *width,
                    pszText: windows::core::PWSTR(wtitle.as_mut_ptr()),
                    ..Default::default()
                };
                SendMessageW(
                    self.hwnd_list,
                    LVM_INSERTCOLUMNW,
                    WPARAM(i),
                    LPARAM(&lvc as *const LVCOLUMNW as isize),
                );
            }
            self.update_header_sort_arrow();
        }
    }

    fn save_column_widths(&mut self) {
        unsafe {
            self.config.col_name_width =
                SendMessageW(self.hwnd_list, LVM_GETCOLUMNWIDTH, WPARAM(0), LPARAM(0)).0 as i32;
            self.config.col_path_width =
                SendMessageW(self.hwnd_list, LVM_GETCOLUMNWIDTH, WPARAM(1), LPARAM(0)).0 as i32;
            self.config.col_size_width =
                SendMessageW(self.hwnd_list, LVM_GETCOLUMNWIDTH, WPARAM(2), LPARAM(0)).0 as i32;
            self.config.col_date_width =
                SendMessageW(self.hwnd_list, LVM_GETCOLUMNWIDTH, WPARAM(3), LPARAM(0)).0 as i32;
            if self.config.show_type_column {
                self.config.col_type_width =
                    SendMessageW(self.hwnd_list, LVM_GETCOLUMNWIDTH, WPARAM(4), LPARAM(0)).0 as i32;
            }
        }
    }

    fn column_index_for_sort(&self, col: SortColumn) -> Option<usize> {
        match col {
            SortColumn::Name => Some(0),
            SortColumn::Path => Some(1),
            SortColumn::Size => Some(2),
            SortColumn::DateModified => Some(3),
            SortColumn::Type => {
                if self.config.show_type_column {
                    Some(4)
                } else {
                    None
                }
            }
        }
    }

    fn update_header_sort_arrow(&self) {
        unsafe {
            let hdr = HWND(SendMessageW(self.hwnd_list, LVM_GETHEADER, WPARAM(0), LPARAM(0)).0 as *mut _);
            if hdr.0.is_null() {
                return;
            }
            let active = self.column_index_for_sort(self.config.sort_column);
            let count = if self.config.show_type_column { 5 } else { 4 };
            for i in 0..count {
                let mut hdi = HDITEMW {
                    mask: HDI_FORMAT,
                    ..Default::default()
                };
                if SendMessageW(hdr, HDM_GETITEMW, WPARAM(i), LPARAM(&mut hdi as *mut _ as isize)).0
                    != 0
                {
                    let mut fmt = hdi.fmt.0 & !(HDF_SORTUP.0 | HDF_SORTDOWN.0);
                    if active == Some(i) {
                        fmt |= if self.config.sort_ascending {
                            HDF_SORTUP.0
                        } else {
                            HDF_SORTDOWN.0
                        };
                    }
                    hdi.fmt = HEADER_CONTROL_FORMAT_FLAGS(fmt);
                    SendMessageW(hdr, HDM_SETITEMW, WPARAM(i), LPARAM(&hdi as *const _ as isize));
                }
            }
        }
    }

    fn apply_theme(&mut self) {
        let colors = theme_for(self.config.dark_mode);
        apply_dwm_dark_mode(self.hwnd, self.config.dark_mode);
        unsafe {
            let label = to_wide(if self.config.dark_mode { "Light" } else { "Dark" });
            let _ = SetWindowTextW(self.hwnd_btn_theme, PCWSTR(label.as_ptr()));
            let _ = DeleteObject(self.edit_brush);
            let _ = DeleteObject(self.bg_brush);
            let _ = DeleteObject(self.row_brush_even);
            let _ = DeleteObject(self.row_brush_odd);
            let _ = DeleteObject(self.row_brush_sel);
            self.edit_brush = CreateSolidBrush(colors.edit_bg);
            self.bg_brush = CreateSolidBrush(colors.toolbar_bg);
            self.row_brush_even = CreateSolidBrush(colors.bg);
            self.row_brush_odd = CreateSolidBrush(colors.alt_bg);
            self.row_brush_sel = CreateSolidBrush(colors.sel_bg);

            // Apply dark/light scrollbar & disable Explorer white hot-track flash
            if self.config.dark_mode {
                SetWindowTheme(self.hwnd_list, w!("DarkMode_Explorer"), PCWSTR::null());
            } else {
                SetWindowTheme(self.hwnd_list, w!("Explorer"), PCWSTR::null());
            }

            SendMessageW(self.hwnd_list, LVM_SETBKCOLOR, WPARAM(0), LPARAM(colors.bg.0 as isize));
            SendMessageW(
                self.hwnd_list,
                LVM_SETTEXTBKCOLOR,
                WPARAM(0),
                LPARAM(colors.bg.0 as isize),
            );
            SendMessageW(
                self.hwnd_list,
                LVM_SETTEXTCOLOR,
                WPARAM(0),
                LPARAM(colors.text.0 as isize),
            );

            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(self.hwnd, None, true);
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(self.hwnd_edit, None, true);
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(self.hwnd_list, None, true);
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(self.hwnd_status, None, true);
            let hdr = HWND(SendMessageW(self.hwnd_list, LVM_GETHEADER, WPARAM(0), LPARAM(0)).0 as *mut _);
            if !hdr.0.is_null() {
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hdr, None, true);
            }
            let _ = windows::Win32::UI::WindowsAndMessaging::DrawMenuBar(self.hwnd);
            for btn in [
                self.hwnd_btn_all,
                self.hwnd_btn_folders,
                self.hwnd_btn_docs,
                self.hwnd_btn_media,
                self.hwnd_btn_apps,
                self.hwnd_btn_theme,
            ] {
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(btn, None, true);
            }
        }
    }

    fn update_status_bar(&mut self) {
        let text = if self.is_indexing && self.results.is_empty() {
            let n = self.indexed_progress.load(Ordering::Relaxed);
            format!("Scanning local drives... ({} objects)", format_with_commas(n))
        } else {
            let sel_count = unsafe {
                SendMessageW(self.hwnd_list, LVM_GETSELECTEDCOUNT, WPARAM(0), LPARAM(0)).0 as usize
            };
            if sel_count == 1 {
                let row = unsafe {
                    SendMessageW(
                        self.hwnd_list,
                        LVM_GETNEXTITEM,
                        WPARAM((-1isize) as usize),
                        LPARAM(LVNI_SELECTED as isize),
                    )
                    .0
                };
                if row >= 0 {
                    if let Some(entry_idx) = self.results.get(row as usize) {
                        let idx = self.index.read();
                        let e = &idx.entries[entry_idx];
                        let path = idx.entry_full_path(entry_idx);
                        let date_str = format_datetime(idx.entry_modified(entry_idx));
                        if e.is_dir() {
                            format!("Date Modified: {date_str}, Path: {path}")
                        } else {
                            format!(
                                "Size: {} bytes, Date Modified: {date_str}, Path: {path}",
                                format_with_commas(idx.entry_size(entry_idx) as usize)
                            )
                        }
                    } else {
                        format!("{} objects", format_with_commas(self.results.len()))
                    }
                } else {
                    format!("{} objects", format_with_commas(self.results.len()))
                }
            } else if sel_count > 1 {
                format!(
                    "{} of {} objects selected",
                    format_with_commas(sel_count),
                    format_with_commas(self.results.len())
                )
            } else if self.is_indexing {
                let n = self.indexed_progress.load(Ordering::Relaxed);
                format!(
                    "{} objects  |  Background scan: {}...",
                    format_with_commas(self.results.len()),
                    format_with_commas(n)
                )
            } else {
                format!(
                    "NE Tech • {} results ({} ms)",
                    format_with_commas(self.results.len()),
                    self.last_search_ms
                )
            }
        };

        let w = to_wide(&text);
        self.status_text = text;
        unsafe {
            SendMessageW(self.hwnd_status, SB_SETTEXTW, WPARAM(0), LPARAM(w.as_ptr() as isize));
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(self.hwnd_status, None, false);
        }
    }

    fn selected_entry_indices(&self) -> Vec<usize> {
        let mut out = Vec::new();
        let mut cur: isize = -1;
        unsafe {
            loop {
                cur = SendMessageW(
                    self.hwnd_list,
                    LVM_GETNEXTITEM,
                    WPARAM(cur as usize),
                    LPARAM(LVNI_SELECTED as isize),
                )
                .0;
                if cur < 0 {
                    break;
                }
                if let Some(entry_idx) = self.results.get(cur as usize) {
                    out.push(entry_idx);
                }
            }
        }
        out
    }

    fn selected_full_paths(&self) -> Vec<String> {
        let indices = self.selected_entry_indices();
        let idx = self.index.read();
        indices.into_iter().map(|i| idx.entry_full_path(i)).collect()
    }

    fn selected_names(&self) -> Vec<String> {
        let indices = self.selected_entry_indices();
        let idx = self.index.read();
        indices
            .into_iter()
            .map(|i| idx.entry_name(i).to_string())
            .collect()
    }

    fn select_all_results(&self) {
        unsafe {
            let lvi = LVITEMW {
                stateMask: LVIS_SELECTED,
                state: LVIS_SELECTED,
                ..Default::default()
            };
            SendMessageW(
                self.hwnd_list,
                LVM_SETITEMSTATE,
                WPARAM((-1isize) as usize),
                LPARAM(&lvi as *const _ as isize),
            );
        }
    }

    fn invert_selection(&self) {
        unsafe {
            SendMessageW(self.hwnd_list, WM_SETREDRAW, WPARAM(0), LPARAM(0));
            for i in 0..self.results.len() {
                let is_sel = (SendMessageW(
                    self.hwnd_list,
                    LVM_GETITEMSTATE,
                    WPARAM(i),
                    LPARAM(LVIS_SELECTED.0 as isize),
                )
                .0 as u32
                    & LVIS_SELECTED.0)
                    != 0;
                let lvi = LVITEMW {
                    stateMask: LVIS_SELECTED,
                    state: if is_sel {
                        LIST_VIEW_ITEM_STATE_FLAGS(0)
                    } else {
                        LVIS_SELECTED
                    },
                    ..Default::default()
                };
                SendMessageW(
                    self.hwnd_list,
                    LVM_SETITEMSTATE,
                    WPARAM(i),
                    LPARAM(&lvi as *const _ as isize),
                );
            }
            SendMessageW(self.hwnd_list, WM_SETREDRAW, WPARAM(1), LPARAM(0));
        }
    }

    fn handle_command(&mut self, cmd_id: u16) {
        match cmd_id {
            ID_FILE_NEW_WINDOW => {
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).spawn();
                }
            }
            ID_FILE_OPEN => {
                let paths = self.selected_full_paths();
                if paths.is_empty() {
                    if let Some(first_idx) = self.results.get(0) {
                        let first = self.index.read().entry_full_path(first_idx);
                        open_file(self.hwnd, &first);
                    }
                } else {
                    for p in paths.iter().take(10) {
                        open_file(self.hwnd, p);
                    }
                }
            }
            ID_FILE_OPEN_PATH => {
                if let Some(first) = self.selected_full_paths().first() {
                    open_containing_folder(self.hwnd, first);
                }
            }
            ID_FILE_COPY_FULL_PATH | ID_EDIT_COPY => {
                let paths = self.selected_full_paths();
                if !paths.is_empty() {
                    copy_text_to_clipboard(self.hwnd, &paths.join("\r\n"));
                }
            }
            ID_FILE_COPY_NAME => {
                let names = self.selected_names();
                if !names.is_empty() {
                    copy_text_to_clipboard(self.hwnd, &names.join("\r\n"));
                }
            }
            ID_FILE_PROPERTIES => {
                if let Some(first) = self.selected_full_paths().first() {
                    show_properties(self.hwnd, first);
                }
            }
            ID_FILE_DELETE => {
                let paths = self.selected_full_paths();
                if !paths.is_empty() && delete_to_recycle_bin(self.hwnd, &paths) {
                    {
                        let mut idx = self.index.write();
                        for p in &paths {
                            idx.remove_path(std::path::Path::new(p));
                        }
                    }
                    self.trigger_search();
                }
            }
            ID_FILE_EXPORT_CSV => {
                let export_path = crate::config::app_data_dir().join("export_results.csv");
                if let Ok(mut w) = std::fs::File::create(&export_path) {
                    use std::io::Write;
                    let _ = writeln!(w, "Name,Path,Size,DateModified");
                    let idx = self.index.read();
                    for row in 0..self.results.len() {
                        let Some(i) = self.results.get(row) else {
                            continue;
                        };
                        let name = idx.entry_name(i).replace('"', "\"\"");
                        let dir = idx.entry_dir(i).replace('"', "\"\"");
                        let dt = format_datetime(idx.entry_modified(i));
                        let sz = idx.entry_size(i);
                        let _ = writeln!(w, "\"{name}\",\"{dir}\",{sz},{dt}");
                    }
                }
                open_containing_folder(self.hwnd, &export_path.to_string_lossy());
            }
            ID_FILE_CLOSE | ID_FILE_EXIT => unsafe {
                let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            ID_EDIT_SELECT_ALL => self.select_all_results(),
            ID_EDIT_INVERT_SEL => self.invert_selection(),
            ID_VIEW_STATUS_BAR => {
                self.config.show_status_bar = !self.config.show_status_bar;
                sync_menu_checks(self.menu, &self.config);
                self.layout_children();
                self.config.save();
            }
            ID_VIEW_TYPE_COL => {
                self.save_column_widths();
                self.config.show_type_column = !self.config.show_type_column;
                sync_menu_checks(self.menu, &self.config);
                self.rebuild_columns();
                self.config.save();
            }
            ID_VIEW_LIGHT_MODE => {
                self.config.dark_mode = false;
                sync_menu_checks(self.menu, &self.config);
                self.apply_theme();
                self.config.save();
            }
            ID_VIEW_DARK_MODE => {
                self.config.dark_mode = !self.config.dark_mode;
                sync_menu_checks(self.menu, &self.config);
                self.apply_theme();
                self.config.save();
            }
            ID_VIEW_SORT_NAME => self.set_sort(SortColumn::Name),
            ID_VIEW_SORT_PATH => self.set_sort(SortColumn::Path),
            ID_VIEW_SORT_SIZE => self.set_sort(SortColumn::Size),
            ID_VIEW_SORT_TYPE => self.set_sort(SortColumn::Type),
            ID_VIEW_SORT_DATE => self.set_sort(SortColumn::DateModified),
            ID_VIEW_SORT_ASC => {
                self.config.sort_ascending = true;
                sync_menu_checks(self.menu, &self.config);
                self.update_header_sort_arrow();
                self.trigger_search();
                self.config.save();
            }
            ID_VIEW_SORT_DESC => {
                self.config.sort_ascending = false;
                sync_menu_checks(self.menu, &self.config);
                self.update_header_sort_arrow();
                self.trigger_search();
                self.config.save();
            }
            ID_VIEW_REFRESH => self.trigger_search(),
            ID_SEARCH_MATCH_CASE => {
                self.config.match_case = !self.config.match_case;
                sync_menu_checks(self.menu, &self.config);
                self.trigger_search();
                self.config.save();
            }
            ID_SEARCH_MATCH_WHOLE_WORD => {
                self.config.match_whole_word = !self.config.match_whole_word;
                sync_menu_checks(self.menu, &self.config);
                self.trigger_search();
                self.config.save();
            }
            ID_SEARCH_MATCH_PATH => {
                self.config.match_path = !self.config.match_path;
                sync_menu_checks(self.menu, &self.config);
                self.trigger_search();
                self.config.save();
            }
            ID_SEARCH_REGEX => {
                self.config.use_regex = !self.config.use_regex;
                sync_menu_checks(self.menu, &self.config);
                self.trigger_search();
                self.config.save();
            }
            ID_SEARCH_FILTER_EVERYTHING => self.set_filter(SearchFilter::Everything),
            ID_SEARCH_FILTER_AUDIO => self.set_filter(SearchFilter::Audio),
            ID_SEARCH_FILTER_COMPRESSED => self.set_filter(SearchFilter::Compressed),
            ID_SEARCH_FILTER_DOCUMENT => self.set_filter(SearchFilter::Document),
            ID_SEARCH_FILTER_EXECUTABLE => self.set_filter(SearchFilter::Executable),
            ID_SEARCH_FILTER_FOLDER => self.set_filter(SearchFilter::Folder),
            ID_SEARCH_FILTER_PICTURE => self.set_filter(SearchFilter::Picture),
            ID_SEARCH_FILTER_VIDEO => self.set_filter(SearchFilter::Video),
            ID_BOOKMARK_ADD => {
                let q = self.get_query_text();
                if !q.trim().is_empty() {
                    self.config.bookmarks.push(Bookmark {
                        name: q.clone(),
                        query: q,
                    });
                    self.config.save();
                    let old = self.menu;
                    self.menu = build_main_menu(self.hwnd, &self.config);
                    destroy_menu(old);
                }
            }
            id if (ID_BOOKMARK_BASE..ID_BOOKMARK_BASE + 50).contains(&id) => {
                let idx = (id - ID_BOOKMARK_BASE) as usize;
                if let Some(bm) = self.config.bookmarks.get(idx) {
                    let wq = to_wide(&bm.query);
                    unsafe {
                        let _ = SetWindowTextW(self.hwnd_edit, PCWSTR(wq.as_ptr()));
                    }
                    self.trigger_search();
                }
            }
            ID_TOOLS_REBUILD_INDEX => {
                self.is_indexing = true;
                self.update_status_bar();
                start_background_scan(
                    self.hwnd,
                    Arc::clone(&self.index),
                    Arc::clone(&self.indexed_progress),
                    Arc::clone(&self.scan_cancel),
                    false,
                    false,
                );
            }
            ID_TOOLS_SYNTAX | ID_HELP_SYNTAX => {
                let msg = to_wide(
                    "Everything Else Search Syntax:\n\n\
                     space      AND (e.g., report 2026)\n\
                     |          OR (e.g., .jpg | .png)\n\
                     !          NOT (e.g., !node_modules)\n\
                     \"...\"      Exact phrase\n\
                     * ?        Wildcards (e.g., *.rs)\n\
                     ext:       Extensions (e.g., ext:rs;toml)\n\
                     file:      Files only\n\
                     folder:    Folders only\n\
                     size:      Size filter (e.g., size:>10mb, size:1kb..5mb)\n\
                     dm:        Date modified (dm:today, dm:thisweek, dm:>2026-01-01)\n\
                     path:      Match full path\n\
                     regex:     Regular expression",
                );
                let cap = to_wide("Search Syntax - Everything Else");
                unsafe {
                    MessageBoxW(
                        self.hwnd,
                        PCWSTR(msg.as_ptr()),
                        PCWSTR(cap.as_ptr()),
                        MB_OK | MB_ICONINFORMATION,
                    );
                }
            }
            ID_HELP_ABOUT => {
                let total = self.index.read().active_count;
                let msg = to_wide(&format!(
                    "Everything Else\nVersion 1.0.0\n\n\
                     Developer: NE Tech\n\
                     Copyright (c) 2026 NE Tech\n\n\
                     Native Windows desktop file search written in Rust.\n\
                     Indexed objects: {}",
                    format_with_commas(total)
                ));
                let cap = to_wide("About Everything Else");
                unsafe {
                    MessageBoxW(
                        self.hwnd,
                        PCWSTR(msg.as_ptr()),
                        PCWSTR(cap.as_ptr()),
                        MB_OK | MB_ICONINFORMATION,
                    );
                }
            }
            _ => {}
        }
    }

    fn set_sort(&mut self, col: SortColumn) {
        if self.config.sort_column == col {
            self.config.sort_ascending = !self.config.sort_ascending;
        } else {
            self.config.sort_column = col;
            self.config.sort_ascending = true;
        }
        sync_menu_checks(self.menu, &self.config);
        self.update_header_sort_arrow();
        self.trigger_search();
        self.config.save();
    }

    fn set_filter(&mut self, filter: SearchFilter) {
        self.config.filter = filter;
        sync_menu_checks(self.menu, &self.config);
        self.trigger_search();
        self.config.save();
        unsafe {
            for btn in [
                self.hwnd_btn_all,
                self.hwnd_btn_folders,
                self.hwnd_btn_docs,
                self.hwnd_btn_media,
                self.hwnd_btn_apps,
            ] {
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(btn, None, true);
            }
        }
    }
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => LRESULT(0),
        WM_SIZE => {
            with_state(|s| s.layout_children());
            LRESULT(0)
        }
        WM_ERASEBKGND => {
            let handled = with_state(|s| {
                let hdc = HDC(wparam.0 as *mut _);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                FillRect(hdc, &rc, s.bg_brush);
                true
            })
            .unwrap_or(false);
            if handled {
                LRESULT(1)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_CTLCOLOREDIT => {
            if let Some(brush) = with_state(|s| {
                let hdc = HDC(wparam.0 as *mut _);
                let colors = theme_for(s.config.dark_mode);
                SetTextColor(hdc, colors.edit_text);
                windows::Win32::Graphics::Gdi::SetBkColor(hdc, colors.edit_bg);
                s.edit_brush.0 as isize
            }) {
                LRESULT(brush)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_UAHDRAWMENU => {
            let handled = with_state(|s| {
                if !s.config.dark_mode {
                    return false;
                }
                let um = &*(lparam.0 as *const UahMenu);
                let mut mbi = windows::Win32::UI::WindowsAndMessaging::MENUBARINFO {
                    cbSize: std::mem::size_of::<windows::Win32::UI::WindowsAndMessaging::MENUBARINFO>() as u32,
                    ..Default::default()
                };
                if windows::Win32::UI::WindowsAndMessaging::GetMenuBarInfo(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::OBJID_MENU,
                    0,
                    &mut mbi,
                )
                .is_ok()
                {
                    let mut win_rc = RECT::default();
                    let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut win_rc);
                    let mut rc = mbi.rcBar;
                    rc.left -= win_rc.left;
                    rc.right -= win_rc.left;
                    rc.top -= win_rc.top;
                    rc.bottom -= win_rc.top;
                    let colors = theme_for(true);
                    let brush = CreateSolidBrush(colors.toolbar_bg);
                    FillRect(um.hdc, &rc, brush);
                    let _ = DeleteObject(brush);
                }
                true
            })
            .unwrap_or(false);
            if handled {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_UAHDRAWMENUITEM => {
            let handled = with_state(|s| {
                if !s.config.dark_mode {
                    return false;
                }
                let udmi = &*(lparam.0 as *const UahDrawMenuItem);
                let colors = theme_for(true);
                let state = udmi.dis.itemState.0;
                let is_hot = (state & 0x0040 /* ODS_HOTLIGHT */) != 0 || (state & 0x0001 /* ODS_SELECTED */) != 0;
                let bg = if is_hot {
                    windows::Win32::Foundation::COLORREF(0x003E3E46)
                } else {
                    colors.toolbar_bg
                };
                let brush = CreateSolidBrush(bg);
                FillRect(udmi.dis.hDC, &udmi.dis.rcItem, brush);
                let _ = DeleteObject(brush);

                let mut buf = [0u16; 64];
                let len = windows::Win32::UI::WindowsAndMessaging::GetMenuStringW(
                    udmi.um.hmenu,
                    udmi.umi.i_position as u32,
                    Some(&mut buf),
                    windows::Win32::UI::WindowsAndMessaging::MF_BYPOSITION,
                ) as usize;
                if len > 0 {
                    SetBkMode(udmi.dis.hDC, TRANSPARENT);
                    SetTextColor(udmi.dis.hDC, colors.text);
                    SelectObject(udmi.dis.hDC, s.font_normal);
                    let mut trc = udmi.dis.rcItem;
                    DrawTextW(
                        udmi.dis.hDC,
                        &mut buf[..len],
                        &mut trc,
                        windows::Win32::Graphics::Gdi::DT_CENTER
                            | DT_VCENTER
                            | DT_SINGLELINE,
                    );
                }
                true
            })
            .unwrap_or(false);
            if handled {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_DRAWITEM => {
            let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
            with_state(|s| draw_owner_button(s, dis));
            LRESULT(1)
        }
        WM_COMMAND => {
            let code = ((wparam.0 >> 16) & 0xFFFF) as u16;
            let id = (wparam.0 & 0xFFFF) as u16;
            if id as isize == IDC_SEARCH_EDIT && code == 0x0300 /* EN_CHANGE */ {
                with_state(|s| s.trigger_search());
                return LRESULT(0);
            }
            match id as isize {
                IDC_BTN_ALL => {
                    with_state(|s| s.set_filter(SearchFilter::Everything));
                    return LRESULT(0);
                }
                IDC_BTN_FOLDERS => {
                    with_state(|s| s.set_filter(SearchFilter::Folder));
                    return LRESULT(0);
                }
                IDC_BTN_DOCS => {
                    with_state(|s| s.set_filter(SearchFilter::Document));
                    return LRESULT(0);
                }
                IDC_BTN_MEDIA => {
                    with_state(|s| s.set_filter(SearchFilter::Picture));
                    return LRESULT(0);
                }
                IDC_BTN_APPS => {
                    with_state(|s| s.set_filter(SearchFilter::Executable));
                    return LRESULT(0);
                }
                IDC_BTN_THEME => {
                    with_state(|s| s.handle_command(ID_VIEW_DARK_MODE));
                    return LRESULT(0);
                }
                _ => {}
            }
            if lparam.0 == 0 {
                with_state(|s| s.handle_command(id));
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NOTIFY => {
            let nm = &*(lparam.0 as *const NMHDR);
            if !nm.hwndFrom.0.is_null() {
                let hdr = HWND(SendMessageW(
                    with_state(|s| s.hwnd_list).unwrap_or_default(),
                    LVM_GETHEADER,
                    WPARAM(0),
                    LPARAM(0),
                ).0 as *mut _);
                if nm.hwndFrom == hdr && nm.code == windows::Win32::UI::Controls::NM_CUSTOMDRAW {
                    let cd = &mut *(lparam.0 as *mut windows::Win32::UI::Controls::NMCUSTOMDRAW);
                    if let Some(res) = with_state(|s| handle_header_custom_draw(s, cd)) {
                        return LRESULT(res as isize);
                    }
                }
                match nm.code {
                    LVN_GETDISPINFOW => {
                        let di = &mut *(lparam.0 as *mut NMLVDISPINFOW);
                        with_state(|s| handle_getdispinfo(s, di));
                        return LRESULT(0);
                    }
                    x if x == windows::Win32::UI::Controls::NM_CUSTOMDRAW => {
                        let cd = &mut *(lparam.0 as *mut NMLVCUSTOMDRAW);
                        if let Some(res) = with_state(|s| handle_custom_draw(s, cd)) {
                            return LRESULT(res as isize);
                        }
                    }
                    LVN_COLUMNCLICK => {
                        let nmlv = &*(lparam.0 as *const NMLISTVIEW);
                        let col = match nmlv.iSubItem {
                            0 => Some(SortColumn::Name),
                            1 => Some(SortColumn::Path),
                            2 => Some(SortColumn::Size),
                            3 => Some(SortColumn::DateModified),
                            4 => Some(SortColumn::Type),
                            _ => None,
                        };
                        if let Some(c) = col {
                            with_state(|s| s.set_sort(c));
                        }
                        return LRESULT(0);
                    }
                    LVN_ITEMCHANGED | LVN_ODSTATECHANGED => {
                        with_state(|s| s.update_status_bar());
                        return LRESULT(0);
                    }
                    NM_DBLCLK | NM_RETURN => {
                        with_state(|s| s.handle_command(ID_FILE_OPEN));
                        return LRESULT(0);
                    }
                    NM_RCLICK => {
                        with_state(|_s| {
                            let mut pt = windows::Win32::Foundation::POINT::default();
                            let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
                            let ctx = build_context_menu();
                            let _ = TrackPopupMenu(ctx, TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, None);
                            destroy_menu(ctx);
                        });
                        return LRESULT(0);
                    }
                    _ => {}
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_APP_INDEX_PROGRESS => {
            with_state(|s| s.update_status_bar());
            LRESULT(0)
        }
        WM_APP_INDEX_DONE => {
            with_state(|s| {
                s.is_indexing = false;
                s.trigger_search();
                s.update_status_bar();
            });
            LRESULT(0)
        }
        WM_APP_FS_CHANGED => {
            with_state(|s| {
                if !s.is_indexing {
                    s.trigger_search();
                }
            });
            LRESULT(0)
        }
        WM_APP_SEARCH_DONE => {
            with_state(|s| {
                let payload = s.pending_search_result.lock().take();
                if let Some(p) = payload {
                    if p.gen_id == s.search_gen.load(Ordering::Relaxed) {
                        s.results = p.results;
                        s.highlight_terms = p.highlight_terms;
                        s.highlight_match_case = p.match_case;
                        s.last_search_ms = p.elapsed_ms;
                        SendMessageW(
                            s.hwnd_list,
                            LVM_SETITEMCOUNT,
                            WPARAM(s.results.len()),
                            LPARAM((LVSICF_NOINVALIDATEALL | LVSICF_NOSCROLL) as isize),
                        );
                        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(s.hwnd_list, None, false);
                        s.update_status_bar();
                        trim_working_set();
                    }
                }
            });
            LRESULT(0)
        }
        WM_CLOSE => {
            with_state(|s| {
                s.save_column_widths();
                let mut wp = WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                if GetWindowPlacement(hwnd, &mut wp).is_ok() {
                    s.config.maximized = wp.showCmd == SW_MAXIMIZE.0 as u32;
                    if wp.showCmd == SW_SHOWNORMAL.0 as u32 {
                        s.config.window_x = wp.rcNormalPosition.left;
                        s.config.window_y = wp.rcNormalPosition.top;
                        s.config.window_width = wp.rcNormalPosition.right - wp.rcNormalPosition.left;
                        s.config.window_height = wp.rcNormalPosition.bottom - wp.rcNormalPosition.top;
                    }
                }
                s.config.save();
                s.scan_cancel.store(true, Ordering::Relaxed);
            });
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            let ptr = STATE_PTR.with(|c| {
                let p = c.get();
                c.set(std::ptr::null_mut());
                p
            });
            if !ptr.is_null() {
                let st = Box::from_raw(ptr);
                let _ = DeleteObject(st.font_normal);
                let _ = DeleteObject(st.font_bold);
                let _ = DeleteObject(st.edit_brush);
                let _ = DeleteObject(st.bg_brush);
                let _ = DeleteObject(st.row_brush_even);
                let _ = DeleteObject(st.row_brush_odd);
                let _ = DeleteObject(st.row_brush_sel);
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn handle_getdispinfo(s: &mut AppState, di: &mut NMLVDISPINFOW) {
    // Custom draw renders all subitems directly via CDRF_SKIPDEFAULT;
    // only supply Name text on demand (fast stack UTF-16 copy, zero heap allocations).
    if di.item.iSubItem != 0 || (di.item.mask & LVIF_TEXT) == Default::default() {
        return;
    }
    let row = di.item.iItem as usize;
    let Some(entry_idx) = s.results.get(row) else {
        return;
    };
    if di.item.pszText.is_null() || di.item.cchTextMax <= 1 {
        return;
    }
    let idx = s.index.read();
    let name = idx.entry_name(entry_idx);
    let max_chars = (di.item.cchTextMax as usize).saturating_sub(1);
    let mut i = 0usize;
    for u in name.encode_utf16() {
        if i >= max_chars {
            break;
        }
        *di.item.pszText.0.add(i) = u;
        i += 1;
    }
    *di.item.pszText.0.add(i) = 0;
}

#[inline]
unsafe fn draw_str_stack(
    hdc: HDC,
    s: &str,
    rc: &mut RECT,
    flags: windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT,
) {
    if s.is_empty() {
        return;
    }
    let mut buf = [0u16; 320];
    let mut len = 0usize;
    for u in s.encode_utf16() {
        if len >= buf.len() {
            break;
        }
        buf[len] = u;
        len += 1;
    }
    if len > 0 {
        DrawTextW(hdc, &mut buf[..len], rc, flags);
    }
}

unsafe fn handle_custom_draw(s: &mut AppState, cd: &mut NMLVCUSTOMDRAW) -> u32 {
    let stage = cd.nmcd.dwDrawStage;
    if stage == CDDS_PREPAINT {
        return CDRF_NOTIFYITEMDRAW;
    }
    if stage == CDDS_ITEMPREPAINT {
        let row = cd.nmcd.dwItemSpec;
        let colors = theme_for(s.config.dark_mode);
        let row_bg = if row % 2 == 1 { colors.alt_bg } else { colors.bg };
        cd.clrTextBk = row_bg;
        cd.clrText = colors.text;
        return CDRF_NOTIFYSUBITEMDRAW;
    }
    if stage == NMCUSTOMDRAW_DRAW_STAGE(CDDS_ITEMPREPAINT.0 | CDDS_SUBITEM.0) {
        let row = cd.nmcd.dwItemSpec;
        if row >= s.results.len() {
            return CDRF_DODEFAULT;
        }
        let subitem = cd.iSubItem;
        let hdc = cd.nmcd.hdc;
        let colors = theme_for(s.config.dark_mode);

        let is_selected = (SendMessageW(
            s.hwnd_list,
            LVM_GETITEMSTATE,
            WPARAM(row),
            LPARAM(LVIS_SELECTED.0 as isize),
        )
        .0 as u32
            & LVIS_SELECTED.0)
            != 0;

        let mut rc = RECT {
            top: subitem,
            left: 0,
            ..Default::default()
        };
        SendMessageW(
            s.hwnd_list,
            LVM_GETSUBITEMRECT,
            WPARAM(row),
            LPARAM(&mut rc as *mut _ as isize),
        );

        let Some(entry_idx) = s.results.get(row) else {
            return CDRF_DODEFAULT;
        };
        let idx = s.index.read();
        let e = &idx.entries[entry_idx];

        let brush = if is_selected {
            s.row_brush_sel
        } else if row % 2 == 1 {
            s.row_brush_odd
        } else {
            s.row_brush_even
        };
        FillRect(hdc, &rc, brush);

        SetBkMode(hdc, TRANSPARENT);
        let text_color = if is_selected { colors.sel_text } else { colors.text };
        SetTextColor(hdc, text_color);

        if subitem == 0 {
            let name = idx.entry_name(entry_idx);
            let icon_idx = s.icon_cache.icon_index(name, e.is_dir());
            if s.icon_cache.sys_imagelist.0 != 0 && icon_idx >= 0 {
                let icon_y = rc.top + ((rc.bottom - rc.top - 16) / 2).max(0);
                let _ = ImageList_Draw(
                    s.icon_cache.sys_imagelist,
                    icon_idx,
                    hdc,
                    rc.left + 4,
                    icon_y,
                    ILD_TRANSPARENT,
                );
            }

            let mut text_rc = rc;
            text_rc.left += 24;
            text_rc.right -= 4;

            if s.highlight_terms.is_empty() {
                SelectObject(hdc, s.font_normal);
                draw_str_stack(
                    hdc,
                    name,
                    &mut text_rc,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
            } else {
                let ranges = find_highlight_ranges(name, &s.highlight_terms, s.highlight_match_case);
                if ranges.is_empty() {
                    SelectObject(hdc, s.font_normal);
                    draw_str_stack(
                        hdc,
                        name,
                        &mut text_rc,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                    );
                } else {
                    draw_highlighted_text(
                        hdc,
                        name,
                        &ranges,
                        text_rc,
                        s.font_normal,
                        s.font_bold,
                        text_color,
                        if is_selected { colors.sel_text } else { colors.highlight_text },
                    );
                }
            }
        } else {
            SelectObject(hdc, s.font_normal);
            let mut text_rc = rc;
            text_rc.left += 6;
            text_rc.right -= 6;
            match subitem {
                1 => {
                    draw_str_stack(
                        hdc,
                        idx.entry_dir(entry_idx),
                        &mut text_rc,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                    );
                }
                2 => {
                    if !e.is_dir() {
                        let s_txt = format_size_kb(idx.entry_size(entry_idx), false);
                        draw_str_stack(
                            hdc,
                            &s_txt,
                            &mut text_rc,
                            DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                        );
                    }
                }
                3 => {
                    let dt = format_datetime(idx.entry_modified(entry_idx));
                    draw_str_stack(
                        hdc,
                        &dt,
                        &mut text_rc,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                    );
                }
                4 => {
                    let t = if e.is_dir() {
                        "File folder".to_string()
                    } else {
                        let ext = idx.entry_ext_lower(entry_idx);
                        if ext.is_empty() {
                            "File".to_string()
                        } else {
                            format!("{} File", ext.to_uppercase())
                        }
                    };
                    draw_str_stack(
                        hdc,
                        &t,
                        &mut text_rc,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                    );
                }
                _ => {}
            }
        }

        return CDRF_SKIPDEFAULT;
    }
    CDRF_DODEFAULT
}

unsafe fn draw_highlighted_text(
    hdc: HDC,
    text: &str,
    ranges: &[(usize, usize)],
    mut rc: RECT,
    font_normal: HFONT,
    font_bold: HFONT,
    normal_color: windows::Win32::Foundation::COLORREF,
    hl_color: windows::Win32::Foundation::COLORREF,
) {
    let mut cursor = 0usize;
    for &(start, end) in ranges {
        if start > cursor && start <= text.len() {
            let seg = &text[cursor..start];
            SetTextColor(hdc, normal_color);
            draw_segment(hdc, seg, &mut rc, font_normal);
        }
        let s = start.max(cursor);
        if end > s && end <= text.len() {
            let seg = &text[s..end];
            SetTextColor(hdc, hl_color);
            draw_segment(hdc, seg, &mut rc, font_bold);
            cursor = end;
        }
        if rc.left >= rc.right {
            return;
        }
    }
    if cursor < text.len() && rc.left < rc.right {
        let seg = &text[cursor..];
        SetTextColor(hdc, normal_color);
        SelectObject(hdc, font_normal);
        let mut w = to_wide(seg);
        let wlen = w.len();
        DrawTextW(
            hdc,
            &mut w[..wlen - 1],
            &mut rc,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
    }
}

unsafe fn draw_segment(hdc: HDC, seg: &str, rc: &mut RECT, font: HFONT) {
    if seg.is_empty() || rc.left >= rc.right {
        return;
    }
    SelectObject(hdc, font);
    let mut w = to_wide(seg);
    let wlen = w.len();
    let slice = &mut w[..wlen - 1];
    let mut measure = *rc;
    DrawTextW(
        hdc,
        slice,
        &mut measure,
        DT_LEFT
            | DT_VCENTER
            | DT_SINGLELINE
            | DT_NOPREFIX
            | windows::Win32::Graphics::Gdi::DT_CALCRECT,
    );
    let seg_w = measure.right - measure.left;
    DrawTextW(
        hdc,
        slice,
        rc,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    rc.left = (rc.left + seg_w).min(rc.right);
}

unsafe fn draw_owner_button(s: &AppState, dis: &DRAWITEMSTRUCT) {
    let hdc = dis.hDC;
    let rc = dis.rcItem;
    let colors = theme_for(s.config.dark_mode);
    let active_filter = match dis.CtlID as isize {
        IDC_BTN_ALL => s.config.filter == SearchFilter::Everything,
        IDC_BTN_FOLDERS => s.config.filter == SearchFilter::Folder,
        IDC_BTN_DOCS => s.config.filter == SearchFilter::Document,
        IDC_BTN_MEDIA => s.config.filter == SearchFilter::Picture,
        IDC_BTN_APPS => s.config.filter == SearchFilter::Executable,
        _ => false,
    };

    let bg = if active_filter {
        colors.sel_bg
    } else if (dis.itemState.0 & 1 /* ODS_SELECTED */) != 0 {
        colors.sel_bg
    } else if s.config.dark_mode {
        windows::Win32::Foundation::COLORREF(0x002E2E34)
    } else {
        windows::Win32::Foundation::COLORREF(0x00FFFFFF)
    };

    let brush = CreateSolidBrush(bg);
    FillRect(hdc, &rc, brush);
    let _ = DeleteObject(brush);

    // Subtle border
    let border_col = if active_filter {
        colors.sel_bg
    } else if s.config.dark_mode {
        windows::Win32::Foundation::COLORREF(0x0045454D)
    } else {
        windows::Win32::Foundation::COLORREF(0x00CBD5E1)
    };
    let border_brush = CreateSolidBrush(border_col);
    windows::Win32::Graphics::Gdi::FrameRect(hdc, &rc, border_brush);
    let _ = DeleteObject(border_brush);

    let mut buf = [0u16; 64];
    let len = GetWindowTextW(dis.hwndItem, &mut buf) as usize;
    if len > 0 {
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(
            hdc,
            if active_filter {
                colors.sel_text
            } else {
                colors.text
            },
        );
        SelectObject(hdc, s.font_normal);
        let mut trc = rc;
        DrawTextW(
            hdc,
            &mut buf[..len],
            &mut trc,
            windows::Win32::Graphics::Gdi::DT_CENTER
                | DT_VCENTER
                | DT_SINGLELINE
                | DT_NOPREFIX,
        );
    }
}

unsafe fn handle_header_custom_draw(
    s: &AppState,
    cd: &mut windows::Win32::UI::Controls::NMCUSTOMDRAW,
) -> u32 {
    let stage = cd.dwDrawStage;
    if stage == CDDS_PREPAINT {
        return CDRF_NOTIFYITEMDRAW;
    }
    if stage == CDDS_ITEMPREPAINT {
        let hdc = cd.hdc;
        let rc = cd.rc;
        let colors = theme_for(s.config.dark_mode);
        let bg = CreateSolidBrush(colors.toolbar_bg);
        FillRect(hdc, &rc, bg);
        let _ = DeleteObject(bg);

        // Right divider line
        let div_rc = RECT {
            left: rc.right - 1,
            top: rc.top + 3,
            right: rc.right,
            bottom: rc.bottom - 3,
        };
        let div_col = if s.config.dark_mode {
            windows::Win32::Foundation::COLORREF(0x0045454D)
        } else {
            windows::Win32::Foundation::COLORREF(0x00CBD5E1)
        };
        let div_brush = CreateSolidBrush(div_col);
        FillRect(hdc, &div_rc, div_brush);
        let _ = DeleteObject(div_brush);

        let col_idx = cd.dwItemSpec;
        let (title, align) = match col_idx {
            0 => ("Name", DT_LEFT),
            1 => ("Path", DT_LEFT),
            2 => ("Size", DT_RIGHT),
            3 => ("Date Modified", DT_LEFT),
            4 => ("Type", DT_LEFT),
            _ => ("", DT_LEFT),
        };
        let arrow = if s.column_index_for_sort(s.config.sort_column) == Some(col_idx) {
            if s.config.sort_ascending { " ▲" } else { " ▼" }
        } else {
            ""
        };
        let full = format!("{title}{arrow}");
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, colors.text);
        SelectObject(hdc, s.font_normal);
        let mut trc = rc;
        trc.left += 6;
        trc.right -= 6;
        let mut w = to_wide(&full);
        let wlen = w.len();
        DrawTextW(
            hdc,
            &mut w[..wlen - 1],
            &mut trc,
            align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        return CDRF_SKIPDEFAULT;
    }
    CDRF_DODEFAULT
}

unsafe extern "system" fn header_sub_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if msg == WM_PAINT || msg == 0x0318 /* WM_PRINTCLIENT */ {
        let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
        let hdc = windows::Win32::Graphics::Gdi::BeginPaint(hwnd, &mut ps);
        let mut client_rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut client_rc);

        let (bg_col, text_col, div_col, font, sort_col_idx, sort_asc, show_type) = with_state(|s| {
            let c = theme_for(s.config.dark_mode);
            let div = if s.config.dark_mode {
                windows::Win32::Foundation::COLORREF(0x0045454D)
            } else {
                windows::Win32::Foundation::COLORREF(0x00CBD5E1)
            };
            (
                c.toolbar_bg,
                c.text,
                div,
                s.font_normal,
                s.column_index_for_sort(s.config.sort_column),
                s.config.sort_ascending,
                s.config.show_type_column,
            )
        })
        .unwrap_or((
            windows::Win32::Foundation::COLORREF(0x00F1F5F9),
            windows::Win32::Foundation::COLORREF(0),
            windows::Win32::Foundation::COLORREF(0x00CBD5E1),
            HFONT::default(),
            Some(0),
            true,
            false,
        ));

        let bg_brush = CreateSolidBrush(bg_col);
        FillRect(hdc, &client_rc, bg_brush);
        let _ = DeleteObject(bg_brush);

        let div_brush = CreateSolidBrush(div_col);
        // Bottom border
        let bot_rc = RECT {
            left: client_rc.left,
            top: client_rc.bottom - 1,
            right: client_rc.right,
            bottom: client_rc.bottom,
        };
        FillRect(hdc, &bot_rc, div_brush);

        let col_count = if show_type { 5 } else { 4 };
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, text_col);
        SelectObject(hdc, font);

        const HDM_GETITEMRECT: u32 = 0x1207;
        for i in 0..col_count {
            let mut irc = RECT::default();
            if SendMessageW(hwnd, HDM_GETITEMRECT, WPARAM(i), LPARAM(&mut irc as *mut _ as isize)).0 != 0 {
                let div_rc = RECT {
                    left: irc.right - 1,
                    top: irc.top + 3,
                    right: irc.right,
                    bottom: irc.bottom - 3,
                };
                FillRect(hdc, &div_rc, div_brush);

                let (title, align) = match i {
                    0 => ("Name", DT_LEFT),
                    1 => ("Path", DT_LEFT),
                    2 => ("Size", DT_RIGHT),
                    3 => ("Date Modified", DT_LEFT),
                    4 => ("Type", DT_LEFT),
                    _ => ("", DT_LEFT),
                };
                let arrow = if sort_col_idx == Some(i) {
                    if sort_asc { " ▲" } else { " ▼" }
                } else {
                    ""
                };
                let full = format!("{title}{arrow}");
                let mut trc = irc;
                trc.left += 6;
                trc.right -= 6;
                let mut w = to_wide(&full);
                let wlen = w.len();
                DrawTextW(
                    hdc,
                    &mut w[..wlen - 1],
                    &mut trc,
                    align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
            }
        }
        let _ = DeleteObject(div_brush);
        let _ = windows::Win32::Graphics::Gdi::EndPaint(hwnd, &ps);
        return LRESULT(0);
    }
    let orig = ORIG_HEADER_PROC.with(|c| c.get());
    if let Some(p) = orig {
        CallWindowProcW(Some(p), hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

unsafe extern "system" fn status_sub_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if msg == WM_PAINT || msg == 0x0318 /* WM_PRINTCLIENT */ {
        let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
        let hdc = windows::Win32::Graphics::Gdi::BeginPaint(hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);

        let (bg_col, text_col, font, text) = with_state(|s| {
            let c = theme_for(s.config.dark_mode);
            (c.toolbar_bg, c.text, s.font_normal, s.status_text.clone())
        })
        .unwrap_or((
            windows::Win32::Foundation::COLORREF(0x00F1F5F9),
            windows::Win32::Foundation::COLORREF(0),
            HFONT::default(),
            String::new(),
        ));

        let brush = CreateSolidBrush(bg_col);
        FillRect(hdc, &rc, brush);
        let _ = DeleteObject(brush);

        if !text.is_empty() {
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, text_col);
            SelectObject(hdc, font);
            let mut trc = rc;
            trc.left += 8;
            trc.right -= 8;
            let mut w = to_wide(&text);
            let wlen = w.len();
            DrawTextW(
                hdc,
                &mut w[..wlen - 1],
                &mut trc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
        }
        let _ = windows::Win32::Graphics::Gdi::EndPaint(hwnd, &ps);
        return LRESULT(0);
    }
    let orig = ORIG_STATUS_PROC.with(|c| c.get());
    if let Some(p) = orig {
        CallWindowProcW(Some(p), hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

#[inline]
fn ctrl_down() -> bool {
    unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 }
}

#[inline]
fn shift_down() -> bool {
    unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 }
}

#[inline]
fn alt_down() -> bool {
    unsafe { (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 }
}

unsafe extern "system" fn edit_sub_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let orig = ORIG_EDIT_PROC.with(|c| c.get());
    match msg {
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_DOWN.0 {
                with_state(|s| {
                    let _ = SetFocus(s.hwnd_list);
                    if !s.results.is_empty() {
                        let lvi = LVITEMW {
                            stateMask: LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0),
                            state: LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0),
                            ..Default::default()
                        };
                        SendMessageW(
                            s.hwnd_list,
                            LVM_SETITEMSTATE,
                            WPARAM(0),
                            LPARAM(&lvi as *const _ as isize),
                        );
                    }
                });
                return LRESULT(0);
            }
            if vk == VK_RETURN.0 {
                with_state(|s| s.handle_command(ID_FILE_OPEN));
                return LRESULT(0);
            }
            if vk == VK_ESCAPE.0 {
                unsafe {
                    let _ = SetWindowTextW(hwnd, w!(""));
                }
                return LRESULT(0);
            }
            if ctrl_down() {
                match vk {
                    0x41 /* A */ => {
                        SendMessageW(hwnd, windows::Win32::UI::Controls::EM_SETSEL, WPARAM(0), LPARAM(-1));
                        return LRESULT(0);
                    }
                    0x44 /* D */ => {
                        with_state(|s| s.handle_command(ID_VIEW_DARK_MODE));
                        return LRESULT(0);
                    }
                    0x49 /* I */ => {
                        with_state(|s| s.handle_command(ID_SEARCH_MATCH_CASE));
                        return LRESULT(0);
                    }
                    0x42 /* B */ => {
                        with_state(|s| s.handle_command(ID_SEARCH_MATCH_WHOLE_WORD));
                        return LRESULT(0);
                    }
                    0x55 /* U */ => {
                        with_state(|s| s.handle_command(ID_SEARCH_MATCH_PATH));
                        return LRESULT(0);
                    }
                    0x52 /* R */ => {
                        with_state(|s| s.handle_command(ID_SEARCH_REGEX));
                        return LRESULT(0);
                    }
                    0x4E /* N */ => {
                        with_state(|s| s.handle_command(ID_FILE_NEW_WINDOW));
                        return LRESULT(0);
                    }
                    0x57 /* W */ => {
                        with_state(|s| s.handle_command(ID_FILE_CLOSE));
                        return LRESULT(0);
                    }
                    _ => {}
                }
            }
            if vk == VK_F5.0 {
                let id = if ctrl_down() {
                    ID_TOOLS_REBUILD_INDEX
                } else {
                    ID_VIEW_REFRESH
                };
                with_state(|s| s.handle_command(id));
                return LRESULT(0);
            }
        }
        WM_CHAR => {
            // Suppress system beep on Enter/Escape in single-line Edit
            if wparam.0 == 13 || wparam.0 == 27 {
                return LRESULT(0);
            }
        }
        _ => {}
    }
    if let Some(p) = orig {
        CallWindowProcW(Some(p), hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

unsafe extern "system" fn list_sub_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_ERASEBKGND {
        let handled = with_state(|s| {
            let hdc = HDC(wparam.0 as *mut _);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let colors = theme_for(s.config.dark_mode);
            let brush = CreateSolidBrush(colors.bg);
            FillRect(hdc, &rc, brush);
            let _ = DeleteObject(brush);
            true
        })
        .unwrap_or(false);
        if handled {
            return LRESULT(1);
        }
    }
    let orig = ORIG_LIST_PROC.with(|c| c.get());
    if msg == WM_KEYDOWN {
        let vk = wparam.0 as u16;
        if vk == VK_RETURN.0 {
            if alt_down() {
                with_state(|s| s.handle_command(ID_FILE_PROPERTIES));
            } else if ctrl_down() {
                with_state(|s| s.handle_command(ID_FILE_OPEN_PATH));
            } else {
                with_state(|s| s.handle_command(ID_FILE_OPEN));
            }
            return LRESULT(0);
        }
        if vk == VK_DELETE.0 {
            with_state(|s| s.handle_command(ID_FILE_DELETE));
            return LRESULT(0);
        }
        if vk == VK_ESCAPE.0 {
            with_state(|s| {
                let _ = SetFocus(s.hwnd_edit);
            });
            return LRESULT(0);
        }
        if vk == VK_F5.0 {
            let id = if ctrl_down() {
                ID_TOOLS_REBUILD_INDEX
            } else {
                ID_VIEW_REFRESH
            };
            with_state(|s| s.handle_command(id));
            return LRESULT(0);
        }
        if ctrl_down() {
            match vk {
                0x41 /* A */ => {
                    with_state(|s| s.select_all_results());
                    return LRESULT(0);
                }
                0x43 /* C */ => {
                    let id = if shift_down() {
                        ID_FILE_COPY_FULL_PATH
                    } else {
                        ID_EDIT_COPY
                    };
                    with_state(|s| s.handle_command(id));
                    return LRESULT(0);
                }
                0x46 /* F */ | 0x4C /* L */ => {
                    with_state(|s| {
                        let _ = SetFocus(s.hwnd_edit);
                        SendMessageW(
                            s.hwnd_edit,
                            windows::Win32::UI::Controls::EM_SETSEL,
                            WPARAM(0),
                            LPARAM(-1),
                        );
                    });
                    return LRESULT(0);
                }
                0x44 /* D */ => {
                    with_state(|s| s.handle_command(ID_VIEW_DARK_MODE));
                    return LRESULT(0);
                }
                0x4E /* N */ => {
                    with_state(|s| s.handle_command(ID_FILE_NEW_WINDOW));
                    return LRESULT(0);
                }
                0x57 /* W */ => {
                    with_state(|s| s.handle_command(ID_FILE_CLOSE));
                    return LRESULT(0);
                }
                _ => {}
            }
        }
    }
    if let Some(p) = orig {
        CallWindowProcW(Some(p), hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

fn format_size_kb(bytes: u64, is_dir: bool) -> String {
    if is_dir {
        return String::new();
    }
    let kb = bytes.div_ceil(1024).max(if bytes > 0 { 1 } else { 0 });
    format!("{} KB", format_with_commas(kb as usize))
}

fn trim_working_set() {
    unsafe {
        let proc = windows::Win32::System::Threading::GetCurrentProcess();
        let _ = windows::Win32::System::Memory::SetProcessWorkingSetSizeEx(
            proc,
            usize::MAX,
            usize::MAX,
            windows::Win32::System::Memory::SETPROCESSWORKINGSETSIZEEX_FLAGS(0),
        );
    }
}

fn local_offset_secs() -> i64 {
    static OFFSET: OnceLock<i64> = OnceLock::new();
    *OFFSET.get_or_init(|| Local::now().offset().local_minus_utc() as i64)
}

fn format_datetime(unix_secs: i64) -> String {
    if unix_secs <= 0 {
        return String::new();
    }
    let local = unix_secs + local_offset_secs();
    let days = local.div_euclid(86_400);
    let secs_of_day = local.rem_euclid(86_400);
    let hour24 = (secs_of_day / 3600) as u32;
    let minute = ((secs_of_day % 3600) / 60) as u32;
    let (ampm, hour12) = if hour24 == 0 {
        ("AM", 12)
    } else if hour24 < 12 {
        ("AM", hour24)
    } else if hour24 == 12 {
        ("PM", 12)
    } else {
        ("PM", hour24 - 12)
    };

    // Howard Hinnant's civil_from_days algorithm (zero allocation / zero OS calls)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{m}/{d}/{year} {hour12}:{minute:02} {ampm}")
}

fn format_with_commas(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

#[allow(dead_code)]
fn unused_font_check(_hwnd: HWND) {
    unsafe {
        let _ = SendMessageW(_hwnd, WM_GETFONT, WPARAM(0), LPARAM(0));
    }
}
