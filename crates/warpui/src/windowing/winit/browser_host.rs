use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use futures::FutureExt;
use futures::future::{LocalBoxFuture, Shared};
use pathfinder_color::ColorU;
use project_browser::{BrowserModel, BrowserTabId, RuntimeAttachment, RuntimeBinding};

use super::{BrowserEnvironment, BrowserPage};
use crate::geometry::rect::RectF;
use crate::platform;

#[derive(Clone, Copy)]
pub enum BrowserHosting {
    Windowed,
    Composed,
}

type EnvironmentFuture = Shared<LocalBoxFuture<'static, Result<BrowserEnvironment, Rc<String>>>>;

pub struct NativePageOutcome {
    attachment: RuntimeAttachment,
    result: Result<(Rc<BrowserPage>, String), String>,
}

impl NativePageOutcome {
    pub fn attachment(&self) -> RuntimeAttachment {
        self.attachment
    }
}

/// One profile/environment for all windows, with physical retirement gated by model drain.
pub struct NativeBrowserRuntime {
    profile: PathBuf,
    debug_port: Option<u16>,
    environment: Option<EnvironmentFuture>,
    pages: HashMap<RuntimeBinding, Rc<BrowserPage>>,
    retired: HashSet<RuntimeBinding>,
    orphans: HashMap<RuntimeAttachment, Rc<BrowserPage>>,
    /// Painted by WebView2 before page content arrives.
    page_background: Option<ColorU>,
}

impl NativeBrowserRuntime {
    pub fn new(profile: PathBuf) -> Self {
        Self::with_debug_port(profile, None)
    }

    /// See [`BrowserEnvironment::create`] for the meaning of `debug_port`.
    pub fn with_debug_port(profile: PathBuf, debug_port: Option<u16>) -> Self {
        Self {
            profile,
            debug_port,
            environment: None,
            pages: HashMap::new(),
            retired: HashSet::new(),
            orphans: HashMap::new(),
            page_background: None,
        }
    }

    pub fn prepare_page(
        &mut self,
        model: &mut BrowserModel,
        tab: BrowserTabId,
        parent: Rc<dyn platform::Window>,
        bounds: RectF,
        hosting: BrowserHosting,
    ) -> Result<
        (
            RuntimeAttachment,
            LocalBoxFuture<'static, NativePageOutcome>,
        ),
        String,
    > {
        if self.retired.iter().any(|binding| binding.tab_id() == tab)
            || self.orphans.keys().any(|ticket| ticket.tab_id() == tab)
        {
            return Err("Browser controller is still retiring".into());
        }
        let url = model
            .tab_context(tab)
            .map_err(|error| error.to_string())?
            .1
            .url
            .to_string();
        let attachment = model
            .prepare_runtime(tab)
            .map_err(|error| error.to_string())?;
        if self
            .environment
            .as_ref()
            .is_some_and(|future| future.peek().is_some_and(|result| result.is_err()))
        {
            self.environment = None;
        }
        let profile = self.profile.clone();
        let port = self.debug_port;
        let background = self.page_background;
        let environment = self
            .environment
            .get_or_insert_with(|| {
                async move {
                    BrowserEnvironment::create(&profile, port)
                        .await
                        .map_err(|error| Rc::new(error.to_string()))
                }
                .boxed_local()
                .shared()
            })
            .clone();
        let future = async move {
            let result = async {
                let environment = environment.await.map_err(|error| (*error).clone())?;
                let page = match hosting {
                    BrowserHosting::Windowed => environment.attach(parent, bounds, &url).await,
                    BrowserHosting::Composed => {
                        environment
                            .attach_composed_hidden(parent, bounds, &url)
                            .await
                    }
                }
                .map_err(|error| error.to_string())?;
                // Older WebView2 runtimes lack this API; the page still works with a white
                // default.
                if let Some(color) = background
                    && let Err(error) = page.set_background_color(color)
                {
                    log::warn!("Failed to set browser page background: {error:#}");
                }
                page.set_visible(false).map_err(|error| error.to_string())?;
                let target = page
                    .devtools_target_id()
                    .await
                    .map_err(|error| error.to_string())?;
                Ok((Rc::new(page), target))
            }
            .await;
            NativePageOutcome { attachment, result }
        }
        .boxed_local();
        Ok((attachment, future))
    }

    pub fn complete_page(
        &mut self,
        model: &mut BrowserModel,
        outcome: NativePageOutcome,
    ) -> Result<RuntimeBinding, String> {
        let ticket = outcome.attachment;
        let (page, target) = match outcome.result {
            Ok(result) => result,
            Err(error) => {
                model.cancel_runtime_attachment(ticket);
                return Err(error);
            }
        };
        match model.bind_runtime(ticket, &target) {
            Ok(binding) => {
                self.pages.insert(binding.clone(), page);
                Ok(binding)
            }
            Err(error) => {
                model.cancel_runtime_attachment(ticket);
                if page.close().is_err() {
                    self.orphans.insert(ticket, page);
                }
                Err(error.to_string())
            }
        }
    }

    /// Applies to live pages and to pages prepared afterwards.
    pub fn set_page_background(&mut self, color: ColorU) {
        if self.page_background == Some(color) {
            return;
        }
        self.page_background = Some(color);
        for page in self.pages.values() {
            if let Err(error) = page.set_background_color(color) {
                log::warn!("Failed to set browser page background: {error:#}");
            }
        }
    }

    pub fn page(&self, binding: &RuntimeBinding) -> Option<Rc<BrowserPage>> {
        if self.retired.contains(binding) {
            None
        } else {
            self.pages.get(binding).cloned()
        }
    }

    /// Pages that are bound and not retiring.
    pub fn live_pages(&self) -> impl Iterator<Item = (&RuntimeBinding, &Rc<BrowserPage>)> {
        self.pages
            .iter()
            .filter(|(binding, _)| !self.retired.contains(*binding))
    }

    pub fn binding_for_tab(&self, tab: BrowserTabId) -> Option<&RuntimeBinding> {
        self.pages
            .keys()
            .find(|binding| binding.tab_id() == tab && !self.retired.contains(*binding))
    }

    pub fn retire_page(
        &mut self,
        model: &mut BrowserModel,
        binding: &RuntimeBinding,
    ) -> Vec<String> {
        model.detach_runtime(binding);
        if self.pages.contains_key(binding) {
            self.retired.insert(binding.clone());
        }
        self.collect_retired(model)
    }

    pub fn collect_retired(&mut self, model: &BrowserModel) -> Vec<String> {
        let obsolete = self
            .pages
            .keys()
            .filter(|binding| model.runtime_binding(binding.tab_id()) != Some(*binding))
            .cloned()
            .collect::<Vec<_>>();
        self.retired.extend(obsolete);
        let mut errors = Vec::new();
        for binding in self.retired.iter().cloned().collect::<Vec<_>>() {
            if let Some(page) = self.pages.get(&binding)
                && let Err(error) = page.set_visible(false)
            {
                errors.push(error.to_string());
            }
            if model.runtime_is_drained(binding.tab_id()) {
                match self.pages.get(&binding).map(|page| page.close()) {
                    Some(Err(error)) => errors.push(error.to_string()),
                    Some(Ok(())) | None => {
                        self.pages.remove(&binding);
                        self.retired.remove(&binding);
                    }
                }
            }
        }
        for ticket in self.orphans.keys().copied().collect::<Vec<_>>() {
            if model.runtime_is_drained(ticket.tab_id()) {
                match self.orphans.get(&ticket).map(|page| page.close()) {
                    Some(Err(error)) => errors.push(error.to_string()),
                    Some(Ok(())) | None => {
                        self.orphans.remove(&ticket);
                    }
                }
            }
        }
        errors
    }
}
