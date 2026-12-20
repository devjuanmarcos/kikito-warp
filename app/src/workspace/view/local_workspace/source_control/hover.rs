use std::collections::HashSet;

use pathfinder_color::ColorU;
use warp_core::ui::Icon;
use warpui::elements::new_scrollable::{NewScrollable, ScrollableAppearance, SingleAxisConfig};
use warpui::elements::{
    AnchorPair, OffsetPositioning, OffsetType, PositionedElementOffsetBounds, PositioningAxis,
    XAxisAnchor, YAxisAnchor,
};
use warpui::elements::{
    Axis, Border, ClippedScrollStateHandle, ConstrainedBox, Container, CrossAxisAlignment, Element,
    Flex, Hoverable, MainAxisSize, ParentElement, ScrollbarWidth, Text, Wrap,
};
use warpui::platform::Cursor;

use crate::appearance::Appearance;
use crate::local_git::{GitCommitDetails, LocalBranch, LocalCommit};
use crate::workspace::action::WorkspaceAction;
use crate::workspace::view::local_workspace::ws_style::{mouse_state, radius, sized_icon};

#[derive(Clone)]
pub(crate) struct GitCommitHover {
    pub commit: LocalCommit,
    pub details: Option<Result<GitCommitDetails, String>>,
    pub scroll: ClippedScrollStateHandle,
}

pub(crate) fn position_id(commit: &str) -> String {
    format!("source_control:commit_hover:{commit}")
}

pub(crate) fn positioning(commit: &str) -> OffsetPositioning {
    let position = position_id(commit);
    OffsetPositioning::from_axes(
        PositioningAxis::relative_to_stack_child(
            &position,
            PositionedElementOffsetBounds::WindowByPosition,
            OffsetType::Pixel(-4.),
            AnchorPair::new(XAxisAnchor::Left, XAxisAnchor::Right),
        )
        .with_conditional_anchor(),
        PositioningAxis::relative_to_stack_child(
            &position,
            PositionedElementOffsetBounds::WindowByPosition,
            OffsetType::Pixel(0.),
            AnchorPair::new(YAxisAnchor::Middle, YAxisAnchor::Middle),
        )
        .with_conditional_anchor(),
    )
}

pub(crate) fn render(
    hover: &GitCommitHover,
    branches: &[LocalBranch],
    has_remote: bool,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = warp_core::ui::theme::Fill::Solid(ColorU::new(26, 26, 26, 255));
    let foreground = theme.main_text_color(background);
    let secondary = theme.sub_text_color(background);
    let commit = &hover.commit;
    let hash = commit.hash.clone();
    let keep_hash = hash.clone();
    let dismiss_hash = hash.clone();
    let mut body = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(4.);
    let time = chrono::DateTime::parse_from_rfc3339(&commit.authored_at)
        .ok()
        .map(|time| time.with_timezone(&chrono::Local));
    let authored = time
        .map(|time| {
            format!(
                "{}, {} ({})",
                commit.author,
                super::super::home::relative_time(time.timestamp_millis()),
                time.format("%B %-d, %Y at %-I:%M %p")
            )
        })
        .unwrap_or_else(|| commit.author.clone());
    body.add_child(
        Text::new(authored, appearance.ui_font_family(), 12.)
            .with_line_height_ratio(19. / 12.)
            .with_color(secondary.into())
            .finish(),
    );
    let message = match &hover.details {
        Some(Ok(details)) => details.message.clone(),
        _ => commit.subject.clone(),
    };
    body.add_child(
        Container::new(
            Text::new(message, appearance.ui_font_family(), 12.)
                .with_line_height_ratio(19. / 12.)
                .with_color(foreground.into())
                .finish(),
        )
        .with_padding_bottom(4.)
        .finish(),
    );
    match &hover.details {
        Some(Ok(details)) => {
            let mut statistics = Wrap::new(Axis::Horizontal).with_spacing(4.).with_child(
                Text::new_inline(
                    format!(
                        "{} {} changed",
                        details.files,
                        if details.files == 1 { "file" } else { "files" }
                    ),
                    appearance.ui_font_family(),
                    12.,
                )
                .with_color(secondary.into())
                .finish(),
            );
            if details.insertions > 0 {
                statistics = statistics.with_child(
                    Text::new_inline(
                        format!(
                            ", {} {}(+)",
                            details.insertions,
                            if details.insertions == 1 {
                                "insertion"
                            } else {
                                "insertions"
                            }
                        ),
                        appearance.ui_font_family(),
                        12.,
                    )
                    .with_color(ColorU::new(129, 184, 139, 255))
                    .finish(),
                );
            }
            if details.deletions > 0 {
                statistics = statistics.with_child(
                    Text::new_inline(
                        format!(
                            ", {} {}(-)",
                            details.deletions,
                            if details.deletions == 1 {
                                "deletion"
                            } else {
                                "deletions"
                            }
                        ),
                        appearance.ui_font_family(),
                        12.,
                    )
                    .with_color(theme.ui_error_color())
                    .finish(),
                );
            }
            body.add_child(
                Container::new(statistics.finish())
                    .with_padding_top(4.)
                    .with_border(Border::top(1.).with_border_fill(theme.outline()))
                    .finish(),
            );
        }
        Some(Err(error)) => body.add_child(
            Text::new(error.clone(), appearance.ui_font_family(), 12.)
                .with_color(theme.ui_error_color())
                .finish(),
        ),
        None => body.add_child(
            Text::new("Carregando estatísticas…", appearance.ui_font_family(), 12.)
                .with_color(secondary.into())
                .finish(),
        ),
    }
    let branches = branches
        .iter()
        .map(|branch| branch.name.as_str())
        .collect::<HashSet<_>>();
    let labels = super::changes::ref_labels(commit, &branches);
    if !labels.is_empty() {
        let mut references = Wrap::new(Axis::Horizontal).with_spacing(4.);
        for label in &labels {
            references = references.with_child(super::changes::ref_pill(
                label,
                ColorU::new(136, 192, 208, 255),
                appearance,
            ));
        }
        body.add_child(
            Container::new(references.finish())
                .with_padding_top(4.)
                .with_border(Border::top(1.).with_border_fill(theme.outline()))
                .finish(),
        );
    }
    let mut footer = Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(10.)
        .with_child(
            Hoverable::new(mouse_state("git-hover-copy", 0), |_| {
                Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(4.)
                    .with_child(
                        Text::new_inline(
                            commit.hash.chars().take(7).collect::<String>(),
                            appearance.ui_font_family(),
                            12.,
                        )
                        .with_color(ColorU::new(129, 161, 193, 255))
                        .finish(),
                    )
                    .with_child(sized_icon(Icon::Copy, secondary, 12.))
                    .finish()
            })
            .with_cursor(Cursor::PointingHand)
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(WorkspaceAction::CopyLocalGitText(hash.clone()))
            })
            .finish(),
        );
    if has_remote {
        let hash = commit.hash.clone();
        footer.add_child(
            Hoverable::new(mouse_state("git-hover-remote", 0), |_| {
                Text::new_inline("Open on GitHub", appearance.ui_font_family(), 12.)
                    .with_color(ColorU::new(129, 161, 193, 255))
                    .finish()
            })
            .with_cursor(Cursor::PointingHand)
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(WorkspaceAction::OpenLocalGitCommitOnGitHub(hash.clone()))
            })
            .finish(),
        );
    }
    body.add_child(
        Container::new(footer.finish())
            .with_padding_top(4.)
            .with_border(Border::top(1.).with_border_fill(theme.outline()))
            .finish(),
    );
    let content = NewScrollable::vertical(
        SingleAxisConfig::Clipped {
            handle: hover.scroll.clone(),
            child: body.finish(),
        },
        secondary.into(),
        foreground.into(),
        warpui::elements::Fill::None,
    )
    .with_vertical_scrollbar(ScrollableAppearance::new(ScrollbarWidth::Auto, true))
    .finish();
    Hoverable::new(mouse_state("git-commit-hover", 0), |_| {
        ConstrainedBox::new(
            Container::new(content)
                .with_vertical_padding(6.)
                .with_horizontal_padding(8.)
                .with_background(background)
                .with_border(Border::all(1.).with_border_fill(theme.outline()))
                .with_corner_radius(radius(4.))
                .finish(),
        )
        .with_max_width(600.)
        .with_max_height(400.)
        .finish()
    })
    .with_defer_events_to_children()
    .on_hover(move |hovered, ctx, _, _| {
        ctx.dispatch_typed_action(if hovered {
            WorkspaceAction::KeepLocalGitCommitHover(keep_hash.clone())
        } else {
            WorkspaceAction::DismissLocalGitCommitHover(dismiss_hash.clone())
        });
    })
    .finish()
}
