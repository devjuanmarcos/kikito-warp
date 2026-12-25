//! The screen that creates or edits an environment, in the place of the project's content.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use kikito_environments::{
    Detected, Environment, Ready, Service, ServiceKind, detect, environment_from, trust,
    update_project,
};
use warpui::elements::{ClippedScrollStateHandle, Element, MouseStateHandle};
use warpui::platform::FilePickerConfiguration;
use warpui::{AppContext, Entity, SingletonEntity, TypedActionView, View, ViewContext, ViewHandle};

use super::{EnvironmentKey, workbench_render};
use crate::appearance::Appearance;
use crate::editor::{EditorView, Event as EditorEvent, SingleLineEditorOptions, TextOptions};
use crate::local_workspace::model::ProjectId;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Field {
    EnvironmentName,
    EnvironmentInstructions,
    ServiceName,
    Folder,
    Command,
    Port,
    Address,
    Timeout,
    Restarts,
    ServiceInstructions,
    VariableName,
    VariableValue,
}

impl Field {
    const ALL: [Self; 12] = [
        Self::EnvironmentName,
        Self::EnvironmentInstructions,
        Self::ServiceName,
        Self::Folder,
        Self::Command,
        Self::Port,
        Self::Address,
        Self::Timeout,
        Self::Restarts,
        Self::ServiceInstructions,
        Self::VariableName,
        Self::VariableValue,
    ];

    fn placeholder(self) -> &'static str {
        match self {
            Self::EnvironmentName => "Ex.: Projeto completo",
            Self::EnvironmentInstructions => "Ex.: abra o Docker antes",
            Self::ServiceName => "Ex.: API",
            Self::Folder => "Pasta do projeto",
            Self::Command => "Ex.: npm run dev",
            Self::Port => "Sem porta",
            Self::Address => "/ ou /api/health",
            Self::Timeout => "60",
            Self::Restarts => "0",
            Self::ServiceInstructions => "Ex.: na primeira vez, rode npm install",
            Self::VariableName => "NOME",
            Self::VariableValue => "valor",
        }
    }
}

/// The kinds of readiness, without the address, which has its own field.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReadyKind {
    Port,
    Address,
    Finished,
    Healthy,
    Opened,
}

impl ReadyKind {
    pub(super) fn of(ready: &Ready) -> Self {
        match ready {
            Ready::Port => Self::Port,
            Ready::Address(_) => Self::Address,
            Ready::Finished => Self::Finished,
            Ready::Healthy => Self::Healthy,
            Ready::Opened => Self::Opened,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Port => "Porta responde",
            Self::Address => "Endereço responde",
            Self::Finished => "Comando termina",
            Self::Healthy => "Container saudável",
            Self::Opened => "Logo que abrir",
        }
    }

    pub(super) fn options(kind: ServiceKind) -> &'static [Self] {
        match kind {
            ServiceKind::Container => &[Self::Port, Self::Healthy, Self::Address, Self::Finished],
            ServiceKind::Command => &[Self::Port, Self::Address, Self::Opened],
            ServiceKind::Preparation => &[Self::Finished],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum WorkbenchAction {
    Close,
    Save,
    ToggleDetected(usize),
    SearchOtherFolder,
    FromScratch,
    AskClaude,
    SelectService(usize),
    AddService,
    RemoveService,
    SetKind(ServiceKind),
    SetReady(ReadyKind),
    ToggleAfter(String),
    /// Adds a port reference to the value being typed.
    InsertPort(String),
    AddVariable,
    EditVariable(String),
    RemoveVariable(String),
    AskDelete,
    ConfirmDelete,
    CancelDelete,
}

pub(crate) enum WorkbenchEvent {
    Closed,
    Saved(EnvironmentKey),
    AskClaude,
}

pub(super) enum Mode {
    /// `None` while the folder is being read.
    Choosing(Option<Vec<Detected>>),
    Editing,
}

pub(crate) struct EnvironmentWorkbench {
    project: ProjectId,
    pub(super) project_name: String,
    folder: PathBuf,
    /// The environment being edited, as last seen in the file.
    original: Option<Environment>,
    pub(super) mode: Mode,
    pub(super) draft: Environment,
    pub(super) selected: usize,
    /// Name the other services still use while the one being typed is empty or repeated.
    referred: Option<String>,
    pub(super) error: Option<String>,
    pub(super) deleting: bool,
    fields: HashMap<Field, ViewHandle<EditorView>>,
    pub(super) form_scroll: ClippedScrollStateHandle,
    pub(super) side_scroll: ClippedScrollStateHandle,
    mouse_states: RefCell<HashMap<(&'static str, String), MouseStateHandle>>,
}

impl EnvironmentWorkbench {
    pub(super) fn new(
        project: ProjectId,
        project_name: String,
        folder: PathBuf,
        environment: Option<Environment>,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        let fields = Field::ALL
            .into_iter()
            .map(|field| (field, Self::input(field, ctx)))
            .collect();
        let is_new = environment.is_none();
        let mut me = Self {
            project,
            project_name,
            folder,
            original: environment.clone(),
            mode: if is_new {
                Mode::Choosing(None)
            } else {
                Mode::Editing
            },
            draft: environment.unwrap_or_default(),
            selected: 0,
            referred: None,
            error: None,
            deleting: false,
            fields,
            form_scroll: ClippedScrollStateHandle::default(),
            side_scroll: ClippedScrollStateHandle::default(),
            mouse_states: RefCell::new(HashMap::new()),
        };
        if is_new {
            me.draft.name = format!("{} completo", me.project_name);
            me.search(me.folder.clone(), ctx);
        }
        me.fill_fields(ctx);
        me
    }

    fn input(field: Field, ctx: &mut ViewContext<Self>) -> ViewHandle<EditorView> {
        let editor = ctx.add_typed_action_view(|ctx| {
            let appearance = Appearance::as_ref(ctx);
            EditorView::single_line(
                SingleLineEditorOptions {
                    text: TextOptions::ui_text(Some(12.), appearance),
                    ..Default::default()
                },
                ctx,
            )
        });
        editor.update(ctx, |editor, ctx| {
            editor.set_placeholder_text(field.placeholder(), ctx)
        });
        ctx.subscribe_to_view(&editor, move |me, _, event, ctx| match event {
            EditorEvent::Edited(_) => {
                me.read_field(field, ctx);
                ctx.notify();
            }
            EditorEvent::Enter if matches!(field, Field::VariableName | Field::VariableValue) => {
                me.add_variable(ctx);
                ctx.notify();
            }
            _ => {}
        });
        editor
    }

    pub(super) fn field(&self, field: Field) -> &ViewHandle<EditorView> {
        &self.fields[&field]
    }

    pub(super) fn focused_field(&self, app: &AppContext) -> Option<ViewHandle<EditorView>> {
        self.fields
            .values()
            .find(|field| field.is_focused(app))
            .cloned()
    }

    pub(super) fn mouse(&self, kind: &'static str, key: &str) -> MouseStateHandle {
        self.mouse_states
            .borrow_mut()
            .entry((kind, key.to_owned()))
            .or_default()
            .clone()
    }

    pub(super) fn is_new(&self) -> bool {
        self.original.is_none()
    }

    pub(super) fn service(&self) -> Option<&Service> {
        self.draft.services.get(self.selected)
    }

    fn text(&self, field: Field, ctx: &AppContext) -> String {
        self.field(field).as_ref(ctx).buffer_text(ctx)
    }

    fn set_text(&self, field: Field, text: &str, ctx: &mut ViewContext<Self>) {
        self.field(field).update(ctx, |editor, ctx| {
            editor.set_buffer_text_ignoring_undo(text, ctx)
        });
    }

    /// Shows the draft and its selected service in the inputs.
    fn fill_fields(&mut self, ctx: &mut ViewContext<Self>) {
        let service = self.service().cloned().unwrap_or_default();
        let address = match &service.ready {
            Ready::Address(address) => address.clone(),
            Ready::Port | Ready::Finished | Ready::Healthy | Ready::Opened => String::new(),
        };
        let port = service
            .port
            .map(|port| port.to_string())
            .unwrap_or_default();
        for (field, text) in [
            (Field::EnvironmentName, self.draft.name.clone()),
            (
                Field::EnvironmentInstructions,
                self.draft.instructions.clone(),
            ),
            (Field::ServiceName, service.name),
            (Field::Folder, service.folder),
            (Field::Command, service.command),
            (Field::Port, port),
            (Field::Address, address),
            (Field::Timeout, service.timeout_seconds.to_string()),
            (Field::Restarts, service.restarts.to_string()),
            (Field::ServiceInstructions, service.instructions),
            (Field::VariableName, String::new()),
            (Field::VariableValue, String::new()),
        ] {
            self.set_text(field, &text, ctx);
        }
    }

    /// Copies what was typed to the draft. Reading the input again after another service was
    /// selected writes back the same value.
    fn read_field(&mut self, field: Field, ctx: &mut ViewContext<Self>) {
        self.error = None;
        let text = self.text(field, ctx);
        match field {
            Field::EnvironmentName => {
                self.draft.name = text.trim().to_owned();
                return;
            }
            Field::EnvironmentInstructions => {
                self.draft.instructions = text;
                return;
            }
            Field::ServiceName => {
                let referred = self.referred.take();
                self.referred = self
                    .draft
                    .rename_service(self.selected, text.trim(), referred);
                return;
            }
            Field::Folder
            | Field::Command
            | Field::Port
            | Field::Address
            | Field::Timeout
            | Field::Restarts
            | Field::ServiceInstructions
            | Field::VariableName
            | Field::VariableValue => {}
        }
        let Some(service) = self.draft.services.get_mut(self.selected) else {
            return;
        };
        match field {
            Field::Folder => service.folder = text.trim().replace('\\', "/"),
            Field::Command => service.command = text,
            Field::Port => service.port = text.trim().parse().ok(),
            Field::Address => {
                if matches!(service.ready, Ready::Address(_)) {
                    service.ready = Ready::Address(normalized_address(&text));
                }
            }
            Field::Timeout => service.timeout_seconds = text.trim().parse().unwrap_or(0),
            Field::Restarts => {
                service.restarts = match text.trim() {
                    "" => 0,
                    // Refused when saving, instead of quietly turning into zero.
                    text => text.parse().unwrap_or(u32::MAX),
                }
            }
            Field::ServiceInstructions => service.instructions = text,
            Field::EnvironmentName
            | Field::EnvironmentInstructions
            | Field::ServiceName
            | Field::VariableName
            | Field::VariableValue => {}
        }
    }

    fn search(&mut self, scan: PathBuf, ctx: &mut ViewContext<Self>) {
        let project = self.folder.clone();
        ctx.spawn(async move { detect(&project, &scan) }, |me, found, ctx| {
            match &mut me.mode {
                Mode::Choosing(Some(known)) => {
                    for item in found {
                        let repeated = known.iter().any(|known| {
                            known.service.folder == item.service.folder
                                && known.service.command == item.service.command
                        });
                        if repeated {
                            continue;
                        }
                        let mut item = item;
                        let base = item.service.name.clone();
                        let mut number = 2;
                        while known
                            .iter()
                            .any(|known| known.service.name == item.service.name)
                        {
                            item.service.name = format!("{base} {number}");
                            number += 1;
                        }
                        known.push(item);
                    }
                }
                mode @ Mode::Choosing(None) => *mode = Mode::Choosing(Some(found)),
                Mode::Editing => {}
            }
            ctx.notify();
        });
    }

    /// Gives back the last usable name to a service left with an empty or repeated one.
    fn settle_name(&mut self) {
        if let Some(name) = self.referred.take()
            && let Some(service) = self.draft.services.get_mut(self.selected)
        {
            service.name = name;
        }
    }

    fn select(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        self.settle_name();
        self.selected = index;
        self.form_scroll = ClippedScrollStateHandle::default();
        self.fill_fields(ctx);
    }

    fn add_variable(&mut self, ctx: &mut ViewContext<Self>) {
        let name = self.text(Field::VariableName, ctx).trim().to_owned();
        let value = self.text(Field::VariableValue, ctx);
        if name.is_empty() {
            return;
        }
        if let Some(service) = self.draft.services.get_mut(self.selected) {
            service.variables.insert(name, value);
        }
        self.set_text(Field::VariableName, "", ctx);
        self.set_text(Field::VariableValue, "", ctx);
    }

    /// The draft as it will be saved.
    pub(super) fn result(&self) -> Environment {
        match &self.mode {
            Mode::Choosing(found) => {
                environment_from(&self.draft.name, found.as_deref().unwrap_or_default())
            }
            Mode::Editing => self.draft.clone(),
        }
    }

    fn save(&mut self, ctx: &mut ViewContext<Self>) {
        // Enter was not pressed on the last variable.
        self.add_variable(ctx);
        let environment = self.result();
        if let Err(error) = environment.validate() {
            self.error = Some(format!("{error:#}."));
            return;
        }
        let original = self.original.as_ref().map(|original| original.name.clone());
        let saved = update_project(&self.folder, |project| {
            if let Some(known) = &mut self.original
                && let Some(current) = project.changed_since(known)
            {
                *known = current.clone();
                anyhow::bail!(
                    "o ambiente mudou no arquivo enquanto você editava. Salve de novo para trocar \
                     pela sua versão"
                );
            }
            let repeated = project.environments.iter().any(|known| {
                known.name == environment.name && Some(&known.name) != original.as_ref()
            });
            anyhow::ensure!(
                !repeated,
                "já existe um ambiente chamado {}",
                environment.name
            );
            match project
                .environments
                .iter_mut()
                .find(|known| Some(&known.name) == original.as_ref())
            {
                Some(known) => *known = environment.clone(),
                None => project.environments.push(environment.clone()),
            }
            Ok(())
        })
        // Whoever wrote the commands here already agreed with them.
        .and_then(|()| trust(&self.folder, &environment));
        match saved {
            Ok(()) => ctx.emit(WorkbenchEvent::Saved(EnvironmentKey {
                project: self.project,
                name: environment.name,
            })),
            Err(error) => self.error = Some(format!("Não salvou: {error:#}.")),
        }
    }

    fn delete(&mut self, ctx: &mut ViewContext<Self>) {
        let original = self.original.as_ref().map(|original| original.name.clone());
        let deleted = update_project(&self.folder, |project| {
            project
                .environments
                .retain(|known| Some(&known.name) != original.as_ref());
            Ok(())
        });
        match deleted {
            Ok(()) => ctx.emit(WorkbenchEvent::Closed),
            Err(error) => self.error = Some(format!("Não excluiu: {error:#}.")),
        }
    }

    fn handle(&mut self, action: &WorkbenchAction, ctx: &mut ViewContext<Self>) {
        match action {
            WorkbenchAction::Close => ctx.emit(WorkbenchEvent::Closed),
            WorkbenchAction::Save => self.save(ctx),
            WorkbenchAction::ToggleDetected(index) => {
                self.error = None;
                if let Mode::Choosing(Some(found)) = &mut self.mode
                    && let Some(item) = found.get_mut(*index)
                {
                    item.selected = !item.selected;
                }
            }
            WorkbenchAction::SearchOtherFolder => {
                ctx.open_file_picker(
                    |result, ctx| {
                        if let Some(folder) = result.ok().and_then(|paths| paths.into_iter().next())
                            && let Some(me) = ctx.handle().upgrade(ctx)
                        {
                            me.update(ctx, |me, ctx| me.search(PathBuf::from(folder), ctx));
                        }
                    },
                    FilePickerConfiguration::new().folders_only(),
                );
            }
            WorkbenchAction::FromScratch => {
                let mut draft = self.result();
                if draft.services.is_empty() {
                    draft.services.push(new_service(&draft));
                }
                self.draft = draft;
                self.mode = Mode::Editing;
                self.select(0, ctx);
            }
            WorkbenchAction::AskClaude => ctx.emit(WorkbenchEvent::AskClaude),
            WorkbenchAction::SelectService(index) => {
                self.add_variable(ctx);
                self.select(*index, ctx);
            }
            WorkbenchAction::AddService => {
                self.settle_name();
                let service = new_service(&self.draft);
                self.draft.services.push(service);
                self.select(self.draft.services.len() - 1, ctx);
            }
            WorkbenchAction::RemoveService => {
                self.settle_name();
                if self.selected < self.draft.services.len() {
                    let removed = self.draft.services.remove(self.selected);
                    for service in &mut self.draft.services {
                        service.after.retain(|name| *name != removed.name);
                    }
                    self.select(self.selected.saturating_sub(1), ctx);
                }
            }
            WorkbenchAction::SetKind(kind) => {
                if let Some(service) = self.draft.services.get_mut(self.selected) {
                    service.kind = *kind;
                    let options = ReadyKind::options(*kind);
                    if !options.contains(&ReadyKind::of(&service.ready)) {
                        service.ready = match options[0] {
                            ReadyKind::Finished => Ready::Finished,
                            ReadyKind::Port
                            | ReadyKind::Address
                            | ReadyKind::Healthy
                            | ReadyKind::Opened => Ready::Port,
                        };
                    }
                }
            }
            WorkbenchAction::SetReady(kind) => {
                let address = normalized_address(&self.text(Field::Address, ctx));
                if let Some(service) = self.draft.services.get_mut(self.selected) {
                    service.ready = match kind {
                        ReadyKind::Port => Ready::Port,
                        ReadyKind::Address => Ready::Address(address.clone()),
                        ReadyKind::Finished => Ready::Finished,
                        ReadyKind::Healthy => Ready::Healthy,
                        ReadyKind::Opened => Ready::Opened,
                    };
                }
                if *kind == ReadyKind::Address {
                    self.set_text(Field::Address, &address, ctx);
                }
            }
            WorkbenchAction::ToggleAfter(name) => {
                if let Some(service) = self.draft.services.get_mut(self.selected) {
                    match service.after.iter().position(|after| after == name) {
                        Some(index) => {
                            service.after.remove(index);
                        }
                        None => service.after.push(name.clone()),
                    }
                }
                self.error = self
                    .draft
                    .start_order()
                    .err()
                    .map(|error| format!("{error:#}."));
            }
            WorkbenchAction::InsertPort(token) => {
                let value = format!("{}{token}", self.text(Field::VariableValue, ctx));
                self.set_text(Field::VariableValue, &value, ctx);
            }
            WorkbenchAction::AddVariable => self.add_variable(ctx),
            WorkbenchAction::EditVariable(name) => {
                let value = self
                    .service()
                    .and_then(|service| service.variables.get(name))
                    .cloned();
                if let Some(value) = value {
                    self.set_text(Field::VariableName, name, ctx);
                    self.set_text(Field::VariableValue, &value, ctx);
                    ctx.focus(self.field(Field::VariableValue));
                }
            }
            WorkbenchAction::RemoveVariable(name) => {
                if let Some(service) = self.draft.services.get_mut(self.selected) {
                    service.variables.remove(name);
                }
            }
            WorkbenchAction::AskDelete => self.deleting = true,
            WorkbenchAction::ConfirmDelete => self.delete(ctx),
            WorkbenchAction::CancelDelete => self.deleting = false,
        }
        ctx.notify();
    }
}

fn new_service(environment: &Environment) -> Service {
    let name = (1..)
        .map(|number| format!("Serviço {number}"))
        .find(|name| environment.service(name).is_none())
        .unwrap_or_default();
    Service {
        name,
        ..Service::default()
    }
}

/// A path always starts with `/`; anything else needs its scheme.
fn normalized_address(text: &str) -> String {
    let text = text.trim();
    if text.starts_with('/') || text.starts_with("http://") {
        text.to_owned()
    } else {
        format!("/{text}")
    }
}

impl Entity for EnvironmentWorkbench {
    type Event = WorkbenchEvent;
}

impl View for EnvironmentWorkbench {
    fn ui_name() -> &'static str {
        "EnvironmentWorkbench"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        workbench_render::render(self, Appearance::as_ref(app), app)
    }
}

impl TypedActionView for EnvironmentWorkbench {
    type Action = WorkbenchAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        self.handle(action, ctx);
    }
}
