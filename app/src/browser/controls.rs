use project_browser::BrowserTabId;
use warpui::ModelContext;

use super::{BrowserCoordinator, BrowserNavigationAction};

impl BrowserCoordinator {
    /// Trusted GUI action; engine events publish resulting document metadata through persistence.
    pub fn control_project_navigation_as_user(
        &mut self,
        tab: BrowserTabId,
        action: BrowserNavigationAction,
        ctx: &mut ModelContext<Self>,
    ) -> Result<(), String> {
        self.project_is_live(tab, ctx)?;
        self.ensure_metadata_available()?;
        let result = (|| {
            let binding = self
                .model()
                .map_err(str::to_owned)?
                .runtime_binding(tab)
                .cloned()
                .ok_or("Browser controller is unavailable")?;
            self.state
                .as_mut()
                .map_err(|error| error.clone())?
                .take_control(tab)
                .map_err(|error| error.to_string())?;
            ctx.notify();
            self.model()
                .map_err(str::to_owned)?
                .authorize_human_input(&binding)
                .map_err(|error| error.to_string())?;
            let (_, page) = self
                .native_page(tab, ctx)
                .ok_or("Browser controller is unavailable")?;
            match action {
                BrowserNavigationAction::Back => page.go_back(),
                BrowserNavigationAction::Forward => page.go_forward(),
                BrowserNavigationAction::Reload => page.reload(),
                BrowserNavigationAction::Stop => page.stop(),
            }
            .map_err(|error| error.to_string())
        })();
        match &result {
            Ok(()) => {
                self.native.errors.remove(&tab);
            }
            Err(error) => {
                self.native.errors.insert(tab, error.clone());
            }
        }
        ctx.notify();
        result
    }
}

#[cfg(test)]
#[path = "controls_tests.rs"]
mod tests;
