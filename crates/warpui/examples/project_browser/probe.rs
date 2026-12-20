use std::cell::{Cell, RefCell};
use std::num::NonZeroU16;
use std::path::PathBuf;
use std::rc::Rc;

use anyhow::{Context as _, Result, bail};
use pathfinder_color::ColorU;
use project_browser::{BrowserModel, BrowserSessionId, BrowserTabId, ProjectId, SessionOwner};
use warpui::r#async::executor::ForegroundTask;
use warpui::elements::{
    Align, Clipped, ConstrainedBox, Container, DispatchEventResult, EventDispatchMode,
    EventHandler, Expanded, Flex, Hoverable, MouseStateHandle, ParentElement, Rect, Stack, Text,
};
use warpui::fonts::FamilyId;
use warpui::geometry::rect::RectF;
use warpui::geometry::vector::vec2f;
use warpui::windowing::winit::browser::{
    BrowserHosting, BrowserInputSurface, BrowserNavigationStatus, BrowserPage, NativeBrowserRuntime,
};
use warpui::{
    AddWindowOptions, AppContext, Element, Entity, SingletonEntity as _, TypedActionView, View,
    ViewContext, platform,
};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN, COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP,
    COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE, COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_LEFT_BUTTON,
    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
};

#[path = "controls.rs"]
mod controls;

struct Options {
    profile: PathBuf,
    debug_port: Option<NonZeroU16>,
    urls: Vec<String>,
    overlay_probe: bool,
    composed: bool,
    native_clip: bool,
    navigation_events: bool,
    navigation_controls: bool,
}

impl Options {
    fn parse() -> Result<Self> {
        let mut options = Self {
            profile: std::env::current_dir()?.join("target/project-browser-profile"),
            debug_port: None,
            urls: Vec::new(),
            overlay_probe: false,
            composed: false,
            native_clip: false,
            navigation_events: false,
            navigation_controls: false,
        };
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--overlay-probe" => options.overlay_probe = true,
                "--composed" => options.composed = true,
                "--native-clip" => options.native_clip = true,
                "--navigation-events" => options.navigation_events = true,
                "--navigation-controls" => options.navigation_controls = true,
                "--profile-dir" => {
                    options.profile = args.next().context("--profile-dir requires a path")?.into();
                }
                "--cdp-port" => {
                    options.debug_port =
                        Some(args.next().context("--cdp-port requires a port")?.parse()?);
                }
                "--url" => options
                    .urls
                    .push(args.next().context("--url requires a URL")?),
                _ => bail!("unknown probe argument: {arg}"),
            }
        }
        if options.urls.is_empty() {
            options.urls = vec!["https://example.com".into(), "https://example.com".into()];
        }
        if !options.profile.is_absolute() {
            bail!("--profile-dir must be an absolute path");
        }
        if options.native_clip && (!options.composed || options.urls.len() != 2) {
            bail!("--native-clip requires --composed and two URLs");
        }
        if options.navigation_controls {
            anyhow::ensure!(
                !options.native_clip,
                "navigation controls probe cannot be combined with native clipping"
            );
            for url in &options.urls {
                controls::fixture_url(url)?;
            }
        }
        Ok(options)
    }
}

pub fn run() -> Result<()> {
    let options = Options::parse()?;
    let pages: Rc<RefCell<Vec<ProbePage>>> = Rc::default();
    let closing = Rc::new(Cell::new(false));
    let closing_pages = pages.clone();
    let callbacks = platform::AppCallbacks {
        on_should_close_window: Some(Box::new(move |_, ctx| {
            if closing.replace(true) {
                return platform::app::ApproveTerminateResult::Cancel;
            }
            let mut pages = closing_pages.borrow_mut();
            let Some(first) = pages.first() else {
                return platform::app::ApproveTerminateResult::Terminate;
            };
            let first = first.native.clone();
            let result = (|| {
                let observer = first.observe_browser_exit()?;
                for page in pages.iter_mut() {
                    page.navigation.take();
                    page.native.close()?;
                }
                Ok::<_, anyhow::Error>(observer)
            })();
            let mut observer = match result {
                Ok(observer) => observer,
                Err(error) => {
                    eprintln!("Browser probe shutdown failed: {error:#}");
                    return platform::app::ApproveTerminateResult::Cancel;
                }
            };
            let app = ctx.weak_app();
            ctx.foreground_executor()
                .spawn(async move {
                    match observer.wait().await {
                        Ok(()) => {
                            println!("Browser probe shutdown: native resources released");
                            if let Some(mut app) = app.upgrade() {
                                app.update(|ctx| {
                                    ctx.terminate_app(platform::TerminationMode::Cancellable, None);
                                });
                            }
                        }
                        Err(error) => eprintln!("Browser probe shutdown failed: {error:#}"),
                    }
                })
                .detach();
            platform::app::ApproveTerminateResult::Cancel
        })),
        on_window_will_close: Some(Box::new(|closed_window, ctx| {
            drop(closed_window);
            ctx.terminate_app(platform::TerminationMode::Cancellable, None);
        })),
        ..Default::default()
    };
    let builder = platform::AppBuilder::new(callbacks, Box::new(()), None);
    builder.run(move |ctx| {
        if options.composed {
            ctx.update_rendering_config(|config| {
                config.backend_preference = Some(platform::GraphicsBackend::Dx12)
            });
        }
        ctx.add_window(AddWindowOptions::default(), move |ctx| {
            ProbeView::new(options, pages, ctx)
        });
    })?;
    Ok(())
}

struct ProbeView {
    pages: Rc<RefCell<Vec<ProbePage>>>,
    model: Rc<RefCell<BrowserModel>>,
    _runtime: Rc<RefCell<NativeBrowserRuntime>>,
    parent: Rc<dyn platform::Window>,
    font: FamilyId,
    overlay_probe: bool,
    composed: bool,
    native_clip: bool,
    _initialization: ForegroundTask,
    overlay_mouse: MouseStateHandle,
    pressed_page: Rc<Cell<Option<BrowserTabId>>>,
}

struct ProbePage {
    session: BrowserSessionId,
    tab: BrowserTabId,
    native: Rc<BrowserPage>,
    navigation: Option<ForegroundTask>,
}

impl ProbeView {
    fn new(
        options: Options,
        pages: Rc<RefCell<Vec<ProbePage>>>,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        let overlay_probe = options.overlay_probe;
        let composed = options.composed;
        let native_clip = options.native_clip;
        let parent = ctx
            .windows()
            .platform_window(ctx.window_id())
            .expect("probe window");
        let font = warpui::fonts::Cache::handle(ctx).update(ctx, |cache, _| {
            cache.load_system_font("Arial").expect("Arial")
        });
        let model = Rc::new(RefCell::new(BrowserModel::default()));
        let runtime = Rc::new(RefCell::new(NativeBrowserRuntime::with_debug_port(
            options.profile.clone(),
            options.debug_port.map(NonZeroU16::get),
        )));
        let runtime_for_task = runtime.clone();
        let model_for_task = model.clone();
        let pages_for_task = pages.clone();
        let parent_for_task = parent.clone();
        let spawner = ctx.spawner();
        let event_executor = ctx.foreground_executor().clone();
        let initialization = ctx.foreground_executor().spawn(async move {
            let result = async {
                for (index, url) in options.urls.iter().enumerate() {
                    let session = model_for_task.borrow_mut().ensure_session(SessionOwner {
                        project_id: ProjectId::new(index as u64 + 1)
                            .context("invalid probe project")?,
                        terminal_session_id: None,
                    })?;
                    let tab = model_for_task.borrow_mut().open_tab(session, url)?;
                    let bounds = RectF::new(vec2f(0., 64.), vec2f(500., 600.));
                    let hosting = if options.composed {
                        BrowserHosting::Composed
                    } else {
                        BrowserHosting::Windowed
                    };
                    let (_, creation) = runtime_for_task
                        .borrow_mut()
                        .prepare_page(
                            &mut model_for_task.borrow_mut(),
                            tab,
                            parent_for_task.clone(),
                            bounds,
                            hosting,
                        )
                        .map_err(anyhow::Error::msg)?;
                    let outcome = creation.await;
                    let binding = runtime_for_task
                        .borrow_mut()
                        .complete_page(&mut model_for_task.borrow_mut(), outcome)
                        .map_err(anyhow::Error::msg)?;
                    let page = runtime_for_task
                        .borrow()
                        .page(&binding)
                        .context("bound native page missing")?;
                    anyhow::ensure!(
                        page.is_composed() == options.composed,
                        "browser hosting mode mismatch"
                    );
                    let attached = async {
                        let verification = async {
                            let lease = model_for_task.borrow_mut().acquire(session, tab)?;
                            let command = model_for_task
                                .borrow_mut()
                                .begin_runtime_command(lease, &binding)?;
                            let response = page.devtools_target_id().await;
                            let completed =
                                model_for_task.borrow_mut().finish_runtime_command(command);
                            let released = model_for_task.borrow_mut().release(lease);
                            anyhow::ensure!(
                                completed,
                                "native command completion must be tracked exactly once"
                            );
                            released?;
                            anyhow::ensure!(
                                response? == binding.target_id(),
                                "native target changed during attachment verification"
                            );
                            Ok::<_, anyhow::Error>(())
                        }
                        .await;
                        if let Err(error) = verification {
                            model_for_task.borrow_mut().detach_runtime(&binding);
                            return Err(error);
                        }
                        Ok::<_, anyhow::Error>((page, binding))
                    }
                    .await;
                    let (page, binding) = attached?;
                    let retired_target = binding.target_id().to_owned();
                    let lease = model_for_task.borrow_mut().acquire(session, tab)?;
                    let command = model_for_task
                        .borrow_mut()
                        .begin_runtime_command(lease, &binding)?;
                    let mut query = Box::pin(page.devtools_target_id());
                    anyhow::ensure!(
                        futures::poll!(&mut query).is_pending(),
                        "native query must be in flight before retirement"
                    );
                    let errors = runtime_for_task
                        .borrow_mut()
                        .retire_page(&mut model_for_task.borrow_mut(), &binding);
                    anyhow::ensure!(errors.is_empty(), "retirement failed: {errors:?}");
                    anyhow::ensure!(!page.is_closed(), "controller closed before command drain");
                    anyhow::ensure!(
                        runtime_for_task.borrow().page(&binding).is_none(),
                        "retired controller remained available"
                    );
                    anyhow::ensure!(
                        query.await? == binding.target_id(),
                        "retained controller changed identity"
                    );
                    anyhow::ensure!(
                        model_for_task.borrow_mut().finish_runtime_command(command),
                        "retired command completion was lost"
                    );
                    let errors = runtime_for_task
                        .borrow_mut()
                        .collect_retired(&model_for_task.borrow());
                    anyhow::ensure!(
                        errors.is_empty() && page.is_closed(),
                        "drained controller did not close: {errors:?}"
                    );
                    page.close()?;
                    for (action, result) in [("back", page.go_back()), ("forward", page.go_forward()), ("reload", page.reload()), ("stop", page.stop())] {
                        anyhow::ensure!(result.is_err(), "closed controller accepted {action}");
                    }
                    anyhow::ensure!(
                        page.devtools_target_id().await.is_err(),
                        "closed controller still accepted CDP"
                    );
                    let (_, creation) = runtime_for_task
                        .borrow_mut()
                        .prepare_page(
                            &mut model_for_task.borrow_mut(),
                            tab,
                            parent_for_task.clone(),
                            bounds,
                            hosting,
                        )
                        .map_err(anyhow::Error::msg)?;
                    let outcome = creation.await;
                    let next_binding = runtime_for_task
                        .borrow_mut()
                        .complete_page(&mut model_for_task.borrow_mut(), outcome)
                        .map_err(anyhow::Error::msg)?;
                    anyhow::ensure!(
                        next_binding != binding,
                        "recreated controller reused its generation"
                    );
                    let page = runtime_for_task
                        .borrow()
                        .page(&next_binding)
                        .context("recreated native page missing")?;
                    let binding = next_binding;
                    if options.navigation_controls {
                        let stopped_web_error = controls::exercise(&page, url).await?;
                        println!("Browser probe controls: {}", serde_json::json!({
                            "project_index": index + 1,
                            "target_id": binding.target_id(),
                            "verified_actions": ["back", "forward", "reload", "stop"],
                            "stopped_web_error": stopped_web_error,
                            "restored_url": url,
                        }));
                    }
                    let navigation = if options.navigation_events {
                        let mut observer = page.observe_navigation()?;
                        let target_id = binding.target_id().to_owned();
                        Some(event_executor.spawn(async move {
                            while let Some(event) = observer.next().await {
                                let payload = match event {
                                    Ok(state) => {
                                        let navigation = match state.navigation {
                                            Some(BrowserNavigationStatus::Starting { id }) => serde_json::json!({"id": id, "loading": true}),
                                            Some(BrowserNavigationStatus::Completed { id, success, web_error }) => serde_json::json!({"id": id, "loading": false, "success": success, "web_error": web_error}),
                                            None => serde_json::Value::Null,
                                        };
                                        serde_json::json!({"project_index": index + 1, "target_id": target_id, "url": state.url, "title": state.title, "document_revision": state.document_revision, "source_revision": state.source_revision, "can_go_back": state.can_go_back, "can_go_forward": state.can_go_forward, "navigation": navigation})
                                    }
                                    Err(error) => serde_json::json!({"project_index": index + 1, "target_id": target_id, "error": error}),
                                };
                                println!("Browser probe navigation: {payload}");
                            }
                        }))
                    } else { None };
                    pages_for_task.borrow_mut().push(ProbePage {
                        session,
                        tab,
                        native: page,
                        navigation,
                    });
                    println!(
                        "Browser probe target: {}",
                        serde_json::json!({
                            "project_index": index + 1,
                            "session_id": session,
                            "tab_id": binding.tab_id(),
                            "target_id": binding.target_id(),
                            "retired_target_id": retired_target,
                            "commands_drained": model_for_task.borrow().runtime_is_drained(tab),
                            "native_retirement_verified": true
                        })
                    );
                }
                layout_pages(
                    &pages_for_task.borrow(),
                    &model_for_task.borrow(),
                    &*parent_for_task,
                    native_clip,
                )?;
                let awaiting = pages_for_task
                    .borrow()
                    .iter()
                    .filter(|page| page.native.awaits_first_frame())
                    .map(|page| page.native.clone())
                    .collect::<Vec<_>>();
                futures::future::try_join_all(
                    awaiting.iter().map(|page| page.reveal_after_first_frame()),
                )
                .await
                .context("native page reveal failed")?;
                let process_id = pages_for_task.borrow()[0].native.browser_process_id()?;
                for page in pages_for_task.borrow().iter() {
                    anyhow::ensure!(
                        page.native.browser_process_id()? == process_id,
                        "pages must share the browser process"
                    );
                }
                spawner
                    .spawn(|_, ctx| ctx.notify())
                    .await
                    .context("probe view closed during initialization")?;
                println!(
                    "Browser probe ready: {} pages; shared process {process_id}",
                    pages_for_task.borrow().len()
                );
                Ok::<_, anyhow::Error>(())
            }
            .await;
            if let Err(error) = result {
                eprintln!("Browser probe failed: {error:#}");
            }
        });
        Self {
            pages,
            model,
            _runtime: runtime,
            parent,
            font,
            overlay_probe,
            composed,
            native_clip,
            _initialization: initialization,
            overlay_mouse: MouseStateHandle::default(),
            pressed_page: Rc::new(Cell::new(None)),
        }
    }
}

fn layout_pages(
    pages: &[ProbePage],
    model: &BrowserModel,
    parent: &dyn platform::Window,
    native_clip: bool,
) -> Result<()> {
    if pages.is_empty() {
        return Ok(());
    }
    let size = parent.size();
    let width = size.x() / pages.len() as f32;
    for (index, page) in pages.iter().enumerate() {
        anyhow::ensure!(
            model
                .visible_tabs(page.session)?
                .iter()
                .any(|tab| tab.id == page.tab),
            "native page is outside its project group"
        );
        if !page.native.is_composed() || (native_clip && index == 0) {
            page.native.set_bounds(RectF::new(
                vec2f(
                    if native_clip {
                        0.
                    } else {
                        index as f32 * width
                    },
                    64.,
                ),
                vec2f(
                    if native_clip { size.x() } else { width },
                    (size.y() - 64.).max(0.),
                ),
            ))?;
        }
        page.native.set_visible(true)?;
    }
    Ok(())
}

impl Entity for ProbeView {
    type Event = ();
}

impl View for ProbeView {
    fn ui_name() -> &'static str {
        "ProjectBrowserProbe"
    }

    fn render(&self, _: &AppContext) -> Box<dyn Element> {
        let _ = layout_pages(
            &self.pages.borrow(),
            &self.model.borrow(),
            &*self.parent,
            self.native_clip,
        );
        let header = Container::new(
            Text::new_inline(
                "Kikito Browser P0: shared profile, independent pages",
                self.font,
                16.,
            )
            .finish(),
        )
        .finish();
        let background = Rect::new()
            .with_background_color(if self.native_clip {
                ColorU::new(0, 0, 0, 128)
            } else {
                ColorU::black()
            })
            .finish();
        let mut content = Stack::new()
            .with_event_dispatch_mode(EventDispatchMode::Broadcast)
            .with_child(background);
        if self.native_clip {
            content = content.with_child(
                Align::new(
                    ConstrainedBox::new(
                        Rect::new().with_background_color(ColorU::black()).finish(),
                    )
                    .with_height(64.)
                    .finish(),
                )
                .top_left()
                .finish(),
            );
        }
        let mut content = content.with_child(header);
        if self.composed {
            let surfaces = Flex::row()
                .with_children(
                    self.pages
                        .borrow()
                        .iter()
                        .enumerate()
                        .filter(|(index, _)| !self.native_clip || *index == 1)
                        .map(|(_, page)| {
                            Expanded::new(
                                1.,
                                BrowserInputSurface::new(
                                    page.native.clone(),
                                    Rect::new().finish(),
                                    |error| {
                                        eprintln!("Browser probe pointer input failed: {error:#}")
                                    },
                                )
                                .finish(),
                            )
                            .finish()
                        }),
                )
                .finish();
            let surfaces = if self.native_clip {
                Clipped::sized(surfaces, vec2f(640., 600.)).finish()
            } else {
                surfaces
            };
            content = content.with_child(Container::new(surfaces).with_margin_top(64.).finish());
        }
        if self.overlay_probe {
            let pages = self.pages.clone();
            content = content.with_child(
                Align::new(
                    Container::new(
                        Hoverable::new(self.overlay_mouse.clone(), |_| {
                            ConstrainedBox::new(
                                Rect::new()
                                    .with_background_color(ColorU::new(255, 0, 255, 255))
                                    .finish(),
                            )
                            .with_width(300.)
                            .with_height(200.)
                            .finish()
                        })
                        .on_mouse_down(move |_, _, _| {
                            if let Some(page) = pages.borrow().first()
                                && let Err(error) = page.native.focus_parent()
                            {
                                eprintln!("Browser probe host focus failed: {error:#}");
                            }
                        })
                        .on_click(|_, _, _| println!("Browser probe overlay clicked"))
                        .finish(),
                    )
                    .with_margin_left(32.)
                    .with_margin_top(32.)
                    .finish(),
                )
                .top_left()
                .finish(),
            );
        }
        let content = content.finish();
        if !self.composed {
            return content;
        }
        let pages = self.pages.clone();
        let parent = self.parent.clone();
        let pressed = self.pressed_page.clone();
        let content = EventHandler::new(content)
            .on_left_mouse_down(move |_, _, position| {
                let pages = pages.borrow();
                if position.y() < 64. {
                    if let Some(page) = pages.first()
                        && let Err(error) = page.native.focus_parent()
                    {
                        eprintln!("Browser probe host focus failed: {error:#}");
                    }
                    return DispatchEventResult::StopPropagation;
                }
                if pages.is_empty() {
                    return DispatchEventResult::PropagateToParent;
                }
                let width = parent.size().x() / pages.len() as f32;
                let Some((index, page)) = pages.iter().enumerate().find(|(index, _)| {
                    position.x() >= *index as f32 * width
                        && position.x() < (*index + 1) as f32 * width
                }) else {
                    return DispatchEventResult::PropagateToParent;
                };
                let local = position - vec2f(index as f32 * width, 64.);
                let result = page
                    .native
                    .focus()
                    .and_then(|()| {
                        page.native.send_mouse_input(
                            COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE,
                            COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
                            0,
                            local,
                        )
                    })
                    .and_then(|()| {
                        page.native.send_mouse_input(
                            COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN,
                            COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_LEFT_BUTTON,
                            0,
                            local,
                        )
                    });
                match result {
                    Ok(()) => pressed.set(Some(page.tab)),
                    Err(error) => eprintln!("Browser probe mouse down failed: {error:#}"),
                }
                DispatchEventResult::StopPropagation
            })
            .finish();
        let pages = self.pages.clone();
        let parent = self.parent.clone();
        let pressed = self.pressed_page.clone();
        EventHandler::new(content)
            .with_always_handle()
            .on_keydown(|_, _, _| {
                println!("Browser probe host key received");
                DispatchEventResult::StopPropagation
            })
            .on_left_mouse_up(move |_, _, position| {
                let Some(tab) = pressed.take() else {
                    return DispatchEventResult::PropagateToParent;
                };
                let pages = pages.borrow();
                if let Some((index, page)) =
                    pages.iter().enumerate().find(|(_, page)| page.tab == tab)
                {
                    let width = parent.size().x() / pages.len() as f32;
                    let local = position - vec2f(index as f32 * width, 64.);
                    if let Err(error) = page.native.send_mouse_input(
                        COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP,
                        COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
                        0,
                        local,
                    ) {
                        eprintln!("Browser probe mouse up failed: {error:#}");
                    }
                }
                DispatchEventResult::StopPropagation
            })
            .finish()
    }
}

impl TypedActionView for ProbeView {
    type Action = ();
}
