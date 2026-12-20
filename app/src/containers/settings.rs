use serde::{Deserialize, Serialize};
use settings::macros::define_settings_group;
use settings::{SupportedPlatforms, SyncToCloud};

use crate::local_workspace::model::ProjectId;

/// A container's project decided by hand in the panel, keyed by container name because compose
/// recreates containers with new ids but the same name.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, schemars::JsonSchema, Serialize)]
pub struct ContainerLink {
    pub container: String,
    /// `None` keeps the container out of every project even when the automatic rules (compose
    /// folder, `kikito.project` label) would place it in one.
    pub project: Option<ProjectId>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, schemars::JsonSchema, Serialize)]
#[schemars(description = "Vínculos manuais entre containers do Docker e projetos do Kikito.")]
pub struct ContainerLinks {
    #[serde(default)]
    pub links: Vec<ContainerLink>,
}

impl settings_value::SettingsValue for ContainerLinks {}

impl ContainerLinks {
    /// The manual decision for `container`: `Some(None)` when it was taken out of its project.
    pub fn get(&self, container: &str) -> Option<Option<ProjectId>> {
        self.links
            .iter()
            .find(|link| link.container == container)
            .map(|link| link.project)
    }

    pub fn set(&mut self, container: &str, project: Option<ProjectId>) {
        match self
            .links
            .iter_mut()
            .find(|link| link.container == container)
        {
            Some(link) => link.project = project,
            None => self.links.push(ContainerLink {
                container: container.to_owned(),
                project,
            }),
        }
    }

    pub fn remove(&mut self, container: &str) {
        self.links.retain(|link| link.container != container);
    }
}

define_settings_group!(ContainersSettings, settings: [
    project_links: ContainerProjectLinks {
        type: ContainerLinks,
        default: ContainerLinks::default(),
        supported_platforms: SupportedPlatforms::ALL,
        sync_to_cloud: SyncToCloud::Never,
        surface: settings::SettingSurfaces::GUI,
        private: true,
    },
]);
