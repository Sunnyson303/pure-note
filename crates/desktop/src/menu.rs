//! 原生菜单与菜单 id → 网页命令的白名单映射。

use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder};
use tauri::{AppHandle, Runtime};

pub const NEW_PAGE: &str = "new-page";
pub const SEARCH: &str = "search";
pub const SETTINGS: &str = "settings";
pub const QUIT: &str = "quit";

/// 只有这三个 id 会映射成网页命令；其余一律忽略。
pub fn command_for(id: &str) -> Option<&'static str> {
    match id {
        NEW_PAGE => Some("new-page"),
        SEARCH => Some("search"),
        SETTINGS => Some("settings"),
        _ => None,
    }
}

pub fn command_script(cmd: &str) -> String {
    format!("window.__pureNoteCommand && window.__pureNoteCommand('{cmd}')")
}

pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let about = PredefinedMenuItem::about(app, Some("关于 pure-note"), None)?;
    let settings = MenuItemBuilder::with_id(SETTINGS, "设置…")
        .accelerator("CmdOrCtrl+,")
        .build(app)?;
    let hide = PredefinedMenuItem::hide(app, Some("隐藏 pure-note"))?;
    let hide_others = PredefinedMenuItem::hide_others(app, Some("隐藏其他"))?;
    let show_all = PredefinedMenuItem::show_all(app, Some("全部显示"))?;
    let quit = MenuItemBuilder::with_id(QUIT, "退出 pure-note")
        .accelerator("CmdOrCtrl+Q")
        .build(app)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let sep3 = PredefinedMenuItem::separator(app)?;
    let sep4 = PredefinedMenuItem::separator(app)?;

    let app_menu = SubmenuBuilder::new(app, "pure-note")
        .items(&[
            &about,
            &sep1,
            &settings,
            &sep2,
            &hide,
            &hide_others,
            &show_all,
            &sep3,
            &quit,
        ])
        .build()?;

    let new_page = MenuItemBuilder::with_id(NEW_PAGE, "新建页面")
        .accelerator("CmdOrCtrl+N")
        .build(app)?;
    let search = MenuItemBuilder::with_id(SEARCH, "搜索…")
        .accelerator("Cmd+K")
        .build(app)?;
    let file_menu = SubmenuBuilder::new(app, "文件")
        .items(&[&new_page, &search])
        .build()?;

    let undo = PredefinedMenuItem::undo(app, Some("撤销"))?;
    let redo = PredefinedMenuItem::redo(app, Some("重做"))?;
    let cut = PredefinedMenuItem::cut(app, Some("剪切"))?;
    let copy = PredefinedMenuItem::copy(app, Some("复制"))?;
    let paste = PredefinedMenuItem::paste(app, Some("粘贴"))?;
    let select_all = PredefinedMenuItem::select_all(app, Some("全选"))?;
    let edit_menu = SubmenuBuilder::new(app, "编辑")
        .items(&[&undo, &redo, &sep4, &cut, &copy, &paste, &select_all])
        .build()?;

    let minimize = PredefinedMenuItem::minimize(app, Some("最小化"))?;
    let maximize = PredefinedMenuItem::maximize(app, Some("缩放"))?;
    let close = PredefinedMenuItem::close_window(app, Some("关闭窗口"))?;
    let window_menu = SubmenuBuilder::new(app, "窗口")
        .items(&[&minimize, &maximize, &close])
        .build()?;

    MenuBuilder::new(app)
        .items(&[&app_menu, &file_menu, &edit_menu, &window_menu])
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_for_is_a_strict_whitelist() {
        assert_eq!(command_for("new-page"), Some("new-page"));
        assert_eq!(command_for("search"), Some("search"));
        assert_eq!(command_for("settings"), Some("settings"));
        assert_eq!(command_for("quit"), None);
        assert_eq!(command_for("NEW-PAGE"), None);
        assert_eq!(command_for(" new-page "), None);
        assert_eq!(command_for(""), None);
    }

    #[test]
    fn command_script_only_embeds_whitelisted_names() {
        for id in ["new-page", "search", "settings"] {
            let cmd = command_for(id).unwrap();
            let script = command_script(cmd);
            assert_eq!(
                script,
                format!("window.__pureNoteCommand && window.__pureNoteCommand('{cmd}')")
            );
            assert!(!script.contains('\\'));
            assert!(!script.contains('"'));
            assert!(script.contains("__pureNoteCommand"));
        }
    }
}
