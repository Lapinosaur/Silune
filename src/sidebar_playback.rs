use crate::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use webview2_com::DevToolsProtocolEventReceivedEventHandler;

pub(crate) type FrameReady = Rc<dyn Fn(&ICoreWebView2Frame2) -> Result<()>>;

#[derive(Default)]
pub(crate) struct Documents {
    frames: RefCell<Vec<ICoreWebView2Frame2>>,
    frame_revision: Cell<u64>,
    idle_checked: Cell<Option<Instant>>,
    navigating: RefCell<BTreeMap<usize, u64>>,
    worlds: RefCell<BTreeMap<String, BTreeSet<i64>>>,
    sequence: Cell<u64>,
}
impl Documents {
    pub(crate) unsafe fn attach(
        self: &Rc<Self>,
        web: &ICoreWebView2,
        on_ready: FrameReady,
    ) -> Result<()> {
        let state = Rc::downgrade(self);
        web.add_NavigationStarting(
            &webview2_com::NavigationStartingEventHandler::create(Box::new(move |_, _| {
                if let Some(s) = state.upgrade() {
                    s.changed();
                }
                Ok(())
            })),
            &mut 0,
        )?;
        let state = Rc::downgrade(self);
        web.cast::<ICoreWebView2_4>()?.add_FrameCreated(
            &webview2_com::FrameCreatedEventHandler::create(Box::new(move |_, args| {
                if let (Some(s), Some(a)) = (state.upgrade(), args) {
                    s.watch_frame(a.Frame()?, on_ready.clone())?;
                }
                Ok(())
            })),
            &mut 0,
        )?;
        for event in [
            "Runtime.executionContextCreated",
            "Runtime.executionContextDestroyed",
            "Runtime.executionContextsCleared",
        ] {
            let state = Rc::downgrade(self);
            web.GetDevToolsProtocolEventReceiver(PCWSTR(wide(event).as_ptr()))?
                .add_DevToolsProtocolEventReceived(
                    &DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
                        let (Some(state), Some(args)) = (state.upgrade(), args) else {
                            return Ok(());
                        };
                        let text = browser::take_string(|p| args.ParameterObjectAsJson(p))?;
                        let data: Value = serde_json::from_str(&text).unwrap_or_default();
                        let session = args
                            .cast::<ICoreWebView2DevToolsProtocolEventReceivedEventArgs2>()
                            .ok()
                            .and_then(|a| browser::take_string(|p| a.SessionId(p)).ok())
                            .unwrap_or_default();
                        let mut sessions = state.worlds.borrow_mut();
                        let worlds = sessions.entry(session).or_default();
                        match event {
                            "Runtime.executionContextCreated"
                                if data["context"]["auxData"]["isDefault"] == true =>
                            {
                                if let Some(id) = data["context"]["id"].as_i64() {
                                    worlds.insert(id);
                                }
                            }
                            "Runtime.executionContextDestroyed" => {
                                if let Some(id) = data["executionContextId"].as_i64() {
                                    worlds.remove(&id);
                                }
                            }
                            "Runtime.executionContextsCleared" => worlds.clear(),
                            _ => {}
                        }
                        Ok(())
                    })),
                    &mut 0,
                )?;
        }
        Ok(())
    }
    unsafe fn watch_frame(
        self: &Rc<Self>,
        frame: ICoreWebView2Frame,
        on_ready: FrameReady,
    ) -> Result<()> {
        if let Ok(parent) = frame.cast::<ICoreWebView2Frame7>() {
            let state = Rc::downgrade(self);
            let on_child_ready = on_ready.clone();
            parent.add_FrameCreated(
                &webview2_com::FrameChildFrameCreatedEventHandler::create(Box::new(
                    move |_, args| {
                        if let (Some(s), Some(a)) = (state.upgrade(), args) {
                            s.watch_frame(a.Frame()?, on_child_ready.clone())?;
                        }
                        Ok(())
                    },
                )),
                &mut 0,
            )?;
        }
        let frame = frame.cast::<ICoreWebView2Frame2>()?;
        // Track the document lifetime separately from the frame handle: navigation
        // can replace the document without destroying or creating a frame.
        let key = frame.as_raw() as usize;
        let state = Rc::downgrade(self);
        frame.add_NavigationStarting(
            &webview2_com::FrameNavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let (Some(s), Some(args)) = (state.upgrade(), args) {
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    s.changed();
                    s.navigating.borrow_mut().insert(key, id);
                }
                Ok(())
            })),
            &mut 0,
        )?;
        let state = Rc::downgrade(self);
        frame.add_NavigationCompleted(
            &webview2_com::FrameNavigationCompletedEventHandler::create(Box::new(
                move |_, args| {
                    if let (Some(s), Some(args)) = (state.upgrade(), args) {
                        let mut id = 0;
                        args.NavigationId(&mut id)?;
                        s.navigating
                            .borrow_mut()
                            .retain(|&frame, nav| frame != key || *nav != id);
                        s.changed();
                    }
                    Ok(())
                },
            )),
            &mut 0,
        )?;
        let state = Rc::downgrade(self);
        frame.add_Destroyed(
            &webview2_com::FrameDestroyedEventHandler::create(Box::new(move |_, _| {
                if let Some(s) = state.upgrade() {
                    s.changed();
                    s.navigating.borrow_mut().remove(&key);
                    s.frames.borrow_mut().retain(|f| f.as_raw() as usize != key);
                }
                Ok(())
            })),
            &mut 0,
        )?;
        self.changed();
        frame.add_DOMContentLoaded(
            &webview2_com::FrameDOMContentLoadedEventHandler::create(Box::new(move |frame, _| {
                if let Some(frame) = frame {
                    on_ready(&frame.cast()?)?;
                }
                Ok(())
            })),
            &mut 0,
        )?;
        let mut frames = self.frames.borrow_mut();
        frames.retain(|f| {
            let mut destroyed = BOOL(0);
            f.IsDestroyed(&mut destroyed).is_ok() && !destroyed.as_bool()
        });
        frames.push(frame);
        Ok(())
    }
    fn changed(&self) {
        self.idle_checked.set(None);
        self.frame_revision
            .set(self.frame_revision.get().wrapping_add(1));
    }
    pub(crate) fn idle_snapshot(&self) -> Option<(Vec<ICoreWebView2Frame2>, u64)> {
        let frames = self.frames.borrow();
        (self.navigating.borrow().is_empty() && frames.len() < 128)
            .then(|| (frames.clone(), self.frame_revision.get()))
    }
    pub(crate) fn confirm_idle(&self, revision: u64, started: Instant, safe: bool) -> bool {
        if self.frame_revision.get() != revision {
            return false;
        }
        if !safe || started.elapsed().as_secs() >= 5 {
            self.changed();
            return false;
        }
        self.idle_checked.set(Some(started));
        true
    }
    pub(crate) fn idle_confirmed(&self) -> bool {
        self.idle_checked
            .get()
            .is_some_and(|at| at.elapsed().as_secs() < 5)
    }
    pub(crate) unsafe fn execute_in_frames(&self, script: PCWSTR) {
        for frame in self.frames.borrow().iter() {
            let _ = frame.ExecuteScript(script, None);
        }
    }
    pub(crate) fn frames(&self) -> Vec<ICoreWebView2Frame2> {
        self.frames.borrow().clone()
    }
    pub(crate) unsafe fn apply(self: &Rc<Self>, web: &ICoreWebView2, action: &str) -> Result<()> {
        let sequence = self.sequence.get().wrapping_add(1);
        self.sequence.set(sequence);
        let script = include_str!("../target/web/sidebar-playback.js")
            .replace("PLAYER_COMMAND", &json!(action).to_string());
        let source = wide(&script);
        web.ExecuteScript(PCWSTR(source.as_ptr()), None)?;
        self.execute_in_frames(PCWSTR(source.as_ptr()));
        if action != "pause" {
            return Ok(());
        }
        // Enumerate only when Pause is pressed. The page's constructors and audio graph stay untouched.
        let main = Rc::new(Target {
            web: web.clone(),
            session: None,
            documents: Rc::downgrade(self),
        });
        self.collect_target(main, sequence)?;
        self.collect_child_processes(web, sequence)
    }
    unsafe fn collect_target(self: &Rc<Self>, target: Rc<Target>, sequence: u64) -> Result<()> {
        if self.sequence.get() != sequence {
            return Ok(());
        }
        let session = target.session.as_deref().unwrap_or_default();
        let worlds = self
            .worlds
            .borrow()
            .get(session)
            .cloned()
            .unwrap_or_default();
        for world in worlds {
            self.collect(target.clone(), world, sequence, "AudioContext")?;
            self.collect(target.clone(), world, sequence, "HTMLMediaElement")?;
        }
        Ok(())
    }
    unsafe fn collect_child_processes(
        self: &Rc<Self>,
        web: &ICoreWebView2,
        sequence: u64,
    ) -> Result<()> {
        let owner = web.clone();
        let state = Rc::downgrade(self);
        page_capture::command(web, w!("Target.getTargetInfo"), json!({}), move |reply| {
            let Some(id) = reply
                .ok()
                .and_then(|v| v["targetInfo"]["targetId"].as_str().map(str::to_owned))
            else {
                return Ok(());
            };
            let page = owner.clone();
            let state = state.clone();
            page_capture::command(
                &owner,
                w!("Target.getTargets"),
                json!({"filter":[{"type":"iframe"},{"exclude":true}]}),
                move |reply| {
                    let Some(docs) = state.upgrade().filter(|s| s.sequence.get() == sequence)
                    else {
                        return Ok(());
                    };
                    let Ok(list) = reply else { return Ok(()) };
                    let Some(frames) = list["targetInfos"].as_array() else {
                        return Ok(());
                    };
                    // Only descend from this WebView. Other windows and extension targets are out of scope.
                    let mut parents = vec![id.clone()];
                    let mut seen = BTreeSet::new();
                    while let Some(parent) = parents.pop() {
                        for frame in frames.iter().filter(|f| {
                            f["type"] == "iframe" && f["parentId"].as_str() == Some(&parent)
                        }) {
                            if let Some(child) = frame["targetId"]
                                .as_str()
                                .filter(|c| seen.insert(c.to_string()))
                            {
                                docs.attach_child(&page, child, sequence)?;
                                parents.push(child.to_owned());
                            }
                        }
                    }
                    Ok(())
                },
            )
        })
    }
    unsafe fn attach_child(
        self: &Rc<Self>,
        web: &ICoreWebView2,
        id: &str,
        sequence: u64,
    ) -> Result<()> {
        let page = web.clone();
        let state = Rc::downgrade(self);
        page_capture::command(
            web,
            w!("Target.attachToTarget"),
            json!({"targetId":id,"flatten":true}),
            move |reply| {
                let Some(session) = reply
                    .ok()
                    .and_then(|v| v["sessionId"].as_str().map(str::to_owned))
                else {
                    return Ok(());
                };
                let target = Rc::new(Target {
                    web: page.clone(),
                    session: Some(session),
                    documents: state.clone(),
                });
                let active = target.clone();
                let state = state.clone();
                target.command(w!("Runtime.enable"), json!({}), move |_| {
                    if let Some(docs) = state.upgrade() {
                        docs.collect_target(active.clone(), sequence)?;
                    }
                    Ok(())
                })
            },
        )
    }
    unsafe fn collect(
        self: &Rc<Self>,
        target: Rc<Target>,
        world: i64,
        sequence: u64,
        kind: &'static str,
    ) -> Result<()> {
        let group = format!("silune-player-{sequence}-{world}-{kind}");
        let process = target.clone();
        let state = Rc::downgrade(self);
        target.command(
            w!("Runtime.evaluate"),
            json!({"contextId":world,"expression":format!("globalThis.{kind}?.prototype"),"objectGroup":group}),
            move |reply| {
                let Some(proto) = object_id(reply, "result") else {
                    return Ok(());
                };
                let host = process.clone();
                let group = group.clone();
                let state = state.clone();
                process.command(
                    w!("Runtime.queryObjects"),
                    json!({"prototypeObjectId":proto,"objectGroup":group}),
                    move |reply| {
                        if let Some(objects) = object_id(reply, "objects").filter(|_| {
                            state
                                .upgrade()
                                .is_some_and(|s| s.sequence.get() == sequence)
                        }) {
                            host.command(
                                w!("Runtime.callFunctionOn"),
                                json!({"objectId":objects,"functionDeclaration":"function(){globalThis[Symbol.for('silune.player.collect')]?.(this)}"}),
                                |_| Ok(()),
                            )?;
                        }
                        host.command(
                            w!("Runtime.releaseObjectGroup"),
                            json!({"objectGroup":group}),
                            |_| Ok(()),
                        )
                    },
                )
            },
        )
    }
}
fn object_id(reply: Result<Value>, field: &str) -> Option<String> {
    reply
        .ok()?
        .get(field)?
        .get("objectId")?
        .as_str()
        .map(str::to_owned)
}

struct Target {
    web: ICoreWebView2,
    session: Option<String>,
    documents: std::rc::Weak<Documents>,
}
impl Target {
    unsafe fn command(
        self: &Rc<Self>,
        method: PCWSTR,
        args: Value,
        done: impl Fn(Result<Value>) -> Result<()> + 'static,
    ) -> Result<()> {
        let active = self.clone();
        page_capture::target_command(
            &self.web,
            self.session.as_deref(),
            method,
            args,
            move |reply| {
                let _keep_attached = &active;
                done(reply)
            },
        )
    }
}
impl Drop for Target {
    fn drop(&mut self) {
        if let Some(id) = &self.session {
            if let Some(docs) = self.documents.upgrade() {
                docs.worlds.borrow_mut().remove(id);
            }
            unsafe {
                let _ = page_capture::command(
                    &self.web,
                    w!("Target.detachFromTarget"),
                    json!({"sessionId":id}),
                    |_| Ok(()),
                );
            }
        }
    }
}
