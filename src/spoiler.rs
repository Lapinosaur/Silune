use crate::*;

pub(crate) fn with_widget(script: &str) -> String {
    let style =
        serde_json::to_string(include_str!("design_system/spoiler.css")).expect("CSS string");
    let widget = include_str!("../target/web/spoiler.js")
        .trim()
        .trim_end_matches(';')
        .replace("SILUNE_SPOILER_STYLE", &style);
    format!("(() => {{ const SILUNE_SPOILER = {widget};\n{script}\n}})();")
}

pub(crate) unsafe fn attach(
    web: &ICoreWebView2,
    env: &ICoreWebView2Environment,
    owner: HWND,
    id: u64,
) -> Result<()> {
    let env = env.cast::<ICoreWebView2Environment9>()?;
    let item = env.CreateContextMenuItem(
        w!("Hide selected text"),
        None,
        COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
    )?;
    item.add_CustomItemSelected(
        &webview2_com::CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
            emit(owner, Event::HideSelection(id));
            Ok(())
        })),
        &mut 0,
    )?;
    web.cast::<ICoreWebView2_11>()?.add_ContextMenuRequested(
        &webview2_com::ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let target = args.ContextMenuTarget()?;
                let mut selected = BOOL(0);
                let mut editable = BOOL(0);
                target.HasSelection(&mut selected)?;
                target.IsEditable(&mut editable)?;
                if selected.as_bool() && !editable.as_bool() {
                    args.MenuItems()?.InsertValueAtIndex(0, &item)?;
                }
            }
            Ok(())
        })),
        &mut 0,
    )
}

pub(crate) unsafe fn hide_selection(tab: &Tab) -> Result<()> {
    if let Some(web) = &tab.web {
        let source = wide(&with_widget(include_str!(
            "../target/web/selection-spoiler.js"
        )));
        let script = PCWSTR(source.as_ptr());
        web.ExecuteScript(script, None)?;
        tab.player_documents.execute_in_frames(script);
    }
    Ok(())
}
