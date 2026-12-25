use settings::{PrivatePreferences, PublicPreferences, Setting as _, SettingsManager};
use warpui_extras::user_preferences;

use super::*;

fn add_in_memory_preferences(ctx: &mut AppContext) {
    ctx.add_singleton_model(|_| {
        PublicPreferences::new(Box::<user_preferences::in_memory::InMemoryPreferences>::default())
    });
    ctx.add_singleton_model(|_| {
        PrivatePreferences::new(Box::<user_preferences::in_memory::InMemoryPreferences>::default())
    });
    ctx.add_singleton_model(|_| SettingsManager::default());
}

fn all_collapsed() -> CollapsedGitSections {
    CollapsedGitSections {
        repositories: true,
        changes: true,
        staged: true,
        working_tree: true,
        merge: true,
        stashes: true,
        movements_open: false,
        graph: true,
    }
}

#[test]
fn default_sections_are_expanded() {
    let sections = CollapsedGitSections::default();
    assert_eq!(sections, GitPanelState::default().collapsed_sections());
    assert!(!sections.repositories);
    assert!(!sections.graph);
}

#[test]
fn restores_saved_sections_when_remembering() {
    let state = GitPanelState::from_preferences(false, true, all_collapsed());
    assert_eq!(state.collapsed_sections(), all_collapsed());
    assert!(!state.graph_current_only);
}

#[test]
fn ignores_saved_sections_when_not_remembering() {
    let state = GitPanelState::from_preferences(true, false, all_collapsed());
    assert_eq!(state.collapsed_sections(), CollapsedGitSections::default());
    assert!(state.graph_current_only);
}

#[test]
fn collapsed_sections_round_trip_through_the_panel() {
    let saved = CollapsedGitSections {
        changes: true,
        merge: true,
        graph: true,
        ..CollapsedGitSections::default()
    };
    let state = GitPanelState::from_preferences(false, true, saved);
    assert!(state.changes_collapsed);
    assert!(state.merge_collapsed);
    assert!(state.graph_collapsed);
    assert!(!state.staged_collapsed);
    assert_eq!(state.collapsed_sections(), saved);
}

#[test]
fn stored_sections_missing_fields_default_to_expanded() {
    let sections: CollapsedGitSections =
        serde_json::from_str(r#"{"graph": true}"#).expect("partial value should deserialize");
    assert_eq!(
        sections,
        CollapsedGitSections {
            graph: true,
            ..CollapsedGitSections::default()
        }
    );
}

#[test]
fn stored_sections_serde_round_trip() {
    let json = serde_json::to_string(&all_collapsed()).expect("sections should serialize");
    let parsed: CollapsedGitSections =
        serde_json::from_str(&json).expect("sections should deserialize");
    assert_eq!(parsed, all_collapsed());
}

#[test]
fn settings_defaults() {
    warpui::App::test((), |mut app| async move {
        app.update(|ctx| {
            add_in_memory_preferences(ctx);
            SourceControlSettings::register(ctx);
        });

        app.read(|ctx| {
            let settings = SourceControlSettings::as_ref(ctx);
            assert!(!*settings.graph_current_branch_only);
            assert!(*settings.remember_collapsed_sections);
            assert_eq!(
                *settings.collapsed_sections,
                CollapsedGitSections::default()
            );
        });
    });
}

#[test]
fn panel_starts_from_stored_sections() {
    warpui::App::test((), |mut app| async move {
        app.update(|ctx| {
            add_in_memory_preferences(ctx);
            SavedCollapsedGitSections::preferences_for_setting(ctx)
                .write_value(
                    SavedCollapsedGitSections::storage_key(),
                    serde_json::to_string(&all_collapsed()).expect("sections serialize"),
                )
                .expect("private preference is writable");
            SourceControlSettings::register(ctx);
        });

        app.read(|ctx| {
            assert_eq!(
                GitPanelState::from_settings(ctx).collapsed_sections(),
                all_collapsed()
            );
        });
    });
}

#[test]
fn saving_the_panel_persists_filter_and_sections() {
    warpui::App::test((), |mut app| async move {
        app.update(|ctx| {
            add_in_memory_preferences(ctx);
            SourceControlSettings::register(ctx);
        });

        app.update(|ctx| {
            let mut panel = GitPanelState::from_settings(ctx);
            panel.graph_current_only = true;
            panel.stashes_collapsed = true;
            save_git_panel_preferences(&panel, ctx);
        });

        app.read(|ctx| {
            let settings = SourceControlSettings::as_ref(ctx);
            assert!(*settings.graph_current_branch_only);
            assert!(settings.collapsed_sections.stashes);

            let stored = SavedCollapsedGitSections::preferences_for_setting(ctx)
                .read_value(SavedCollapsedGitSections::storage_key())
                .expect("private preferences should be readable")
                .expect("collapsed sections should be stored");
            let stored: CollapsedGitSections =
                serde_json::from_str(&stored).expect("stored sections should deserialize");
            assert!(stored.stashes);
            assert!(!stored.graph);
        });
    });
}

#[test]
fn saving_skips_sections_when_not_remembering() {
    warpui::App::test((), |mut app| async move {
        app.update(|ctx| {
            add_in_memory_preferences(ctx);
            SourceControlSettings::register(ctx);
        });

        app.update(|ctx| {
            SourceControlSettings::handle(ctx).update(ctx, |settings, ctx| {
                settings.remember_collapsed_sections.set_value(false, ctx)
            })
        })
        .expect("setting update should succeed");

        app.update(|ctx| {
            let mut panel = GitPanelState::from_settings(ctx);
            panel.graph_collapsed = true;
            save_git_panel_preferences(&panel, ctx);
        });

        app.read(|ctx| {
            assert_eq!(
                *SourceControlSettings::as_ref(ctx).collapsed_sections,
                CollapsedGitSections::default()
            );
        });
    });
}
