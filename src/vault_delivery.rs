use super::*;
pub(super) unsafe fn start(
    web: &ICoreWebView2,
    owner: HWND,
    id: u64,
    account: Account,
) -> Result<()> {
    protocol(
        web,
        "Page.getFrameTree",
        serde_json::json!({}),
        move |web, tree| {
            let frame = &tree["frameTree"]["frame"];
            if frame["securityOrigin"].as_str() != Some(&account.origin) {
                return Ok(());
            }
            let Some(frame_id) = frame["id"].as_str() else {
                return Ok(());
            };
            protocol(
                &web,
                "Page.createIsolatedWorld",
                serde_json::json!({"frameId":frame_id,"worldName":"Aeris saved sign-ins"}),
                move |web, world| {
                    let Some(context) = world["executionContextId"].as_u64() else {
                        return Ok(());
                    };
                    let expression = format!(
                        "globalThis.origin === {} ? ({}) : null",
                        serde_json::json!(account.origin),
                        include_str!("../target/web/vault-fill.js")
                    );
                    protocol(
                        &web,
                        "Runtime.evaluate",
                        serde_json::json!({"contextId":context,"expression":expression,"objectGroup":"aeris-vault"}),
                        move |_, evaluated| {
                            if evaluated["result"]["type"] == "function" {
                                if let Some(object) = evaluated["result"]["objectId"].as_str() {
                                    emit(owner, Event::VaultField(id, account, object.into()));
                                }
                            }
                            Ok(())
                        },
                    )
                },
            )
        },
    )
}
// The remote function is bound to a verified isolated world. Its identifier
// becomes invalid when navigation destroys the original document.
pub(super) unsafe fn deliver(
    web: &ICoreWebView2,
    owner: HWND,
    id: u64,
    object: String,
    account: &Account,
    password: &str,
) -> Result<()> {
    #[derive(serde::Serialize)]
    struct Argument<'a> {
        value: &'a str,
    }
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Call<'a> {
        object_id: &'a str,
        function_declaration: &'a str,
        arguments: [Argument<'a>; 3],
        return_by_value: bool,
    }
    let payload = Zeroizing::new(
        serde_json::to_string(&Call {
            object_id: &object,
            function_declaration:
                "function(origin,user,password){return this([origin,user,password])}",
            arguments: [
                Argument {
                    value: &account.origin,
                },
                Argument {
                    value: &account.user,
                },
                Argument { value: password },
            ],
            return_by_value: true,
        })
        .map_err(|_| Error::from(E_INVALIDARG))?,
    );
    let args = Zeroizing::new(wide(&payload));
    let release = web.clone();
    web.CallDevToolsProtocolMethod(
        w!("Runtime.callFunctionOn"),
        PCWSTR(args.as_ptr()),
        &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
            move |status, data| {
                let ok = status.is_ok()
                    && serde_json::from_str::<serde_json::Value>(&data)
                        .ok()
                        .is_some_and(|v| v["result"]["value"] == true);
                emit(owner, Event::VaultFilled(id, ok));
                protocol(
                    &release,
                    "Runtime.releaseObject",
                    serde_json::json!({"objectId":object}),
                    |_, _| Ok(()),
                )
            },
        )),
    )
}
unsafe fn protocol(
    web: &ICoreWebView2,
    method: &str,
    args: serde_json::Value,
    next: impl FnOnce(ICoreWebView2, serde_json::Value) -> Result<()> + 'static,
) -> Result<()> {
    let keep = web.clone();
    let callback = webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
        move |status, data| {
            if status.is_ok() {
                if let Ok(value) = serde_json::from_str(&data) {
                    next(keep, value)?;
                }
            }
            Ok(())
        },
    ));
    web.CallDevToolsProtocolMethod(
        PCWSTR(wide(method).as_ptr()),
        PCWSTR(wide(&args.to_string()).as_ptr()),
        &callback,
    )
}
