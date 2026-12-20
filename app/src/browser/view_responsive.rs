//! Responsive mode chrome of the browser pane: the toolbar toggle, the device bar, the breakpoint
//! ruler and the stage that fits the emulated viewport into the page area. Layout follows the
//! "Navegador responsivo" mock.

use std::rc::Rc;

use pathfinder_color::ColorU;
use pathfinder_geometry::rect::RectF;
use pathfinder_geometry::vector::{vec2f, Vector2F};
use warp_core::ui::color::blend::Blend;
use warp_core::ui::theme::{Fill, WarpTheme};
use warp_core::ui::Icon;
use warpui::elements::{
    Border, ChildAnchor, ChildView, ConstrainedBox, Container, CrossAxisAlignment, Dismiss,
    DispatchEventResult, DropShadow, EventHandler, Expanded, Flex, Hoverable, MainAxisAlignment,
    MainAxisSize, OffsetPositioning, ParentAnchor, ParentElement, ParentOffsetBounds, Point, Rect,
    Shrinkable, Stack, Text,
};
use warpui::event::DispatchedEvent;
use warpui::platform::Cursor;
use warpui::text_layout::ClipConfig;
use warpui::{
    AfterLayoutContext, AppContext, Element, EventContext, LayoutContext, PaintContext,
    SizeConstraint, ViewHandle,
};

use super::responsive::{
    Breakpoint, ResponsiveState, DPR_CHOICES, PRESETS, QUICK_GROUPS, WIDTH_CHIPS,
};
use super::view::{dispatch, fg_overlay, mouse_state, radius, sized_icon, BrowserAction};
use crate::appearance::Appearance;
use crate::editor::EditorView;

const DEVICE_BAR_HEIGHT: f32 = 36.;
const CONTROL_HEIGHT: f32 = 24.;
const SIDE_INPUT_WIDTH: f32 = 58.;
const SEGMENT_HEIGHT: f32 = 22.;
const PRESET_MENU_WIDTH: f32 = 220.;

fn label(
    appearance: &Appearance,
    text: impl Into<String>,
    size: f32,
    color: Fill,
) -> Box<dyn Element> {
    Text::new_inline(text.into(), appearance.ui_font_family(), size)
        .with_color(color.into())
        .soft_wrap(false)
        .finish()
}

fn mono(
    appearance: &Appearance,
    text: impl Into<String>,
    size: f32,
    color: Fill,
) -> Box<dyn Element> {
    Text::new_inline(text.into(), appearance.monospace_font_family(), size)
        .with_color(color.into())
        .soft_wrap(false)
        .finish()
}

/// Small device bar button. `outlined` draws the `.btn.sm.outline` border, `on` the pressed state.
fn bar_button(
    theme: &WarpTheme,
    key: (&'static str, u64),
    content: Box<dyn Element>,
    outlined: bool,
    on: bool,
    action: BrowserAction,
) -> Box<dyn Element> {
    let hover = fg_overlay(theme, 10);
    let border = fg_overlay(theme, 20);
    let accent = theme.accent();
    Hoverable::new(mouse_state(key.0, key.1), move |mouse| {
        let mut body = Container::new(
            ConstrainedBox::new(
                Flex::row()
                    .with_main_axis_alignment(MainAxisAlignment::Center)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(content)
                    .finish(),
            )
            .with_height(CONTROL_HEIGHT - 2.)
            .finish(),
        )
        .with_padding_left(8.)
        .with_padding_right(8.)
        .with_corner_radius(radius(4.))
        .with_border(Border::all(1.).with_border_fill(if on {
            accent
        } else if outlined {
            border
        } else {
            Fill::Solid(ColorU::transparent_black())
        }));
        if on {
            body = body.with_background(accent.with_opacity(25));
        } else if mouse.is_mouse_over_element() {
            body = body.with_background(hover);
        }
        body.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| dispatch(ctx, action.clone()))
    .finish()
}

/// The "Modo responsivo" split button: the phone toggles the mode with the last used settings and
/// the chevron opens one-click presets.
pub(super) fn toolbar_toggle(
    appearance: &Appearance,
    theme: &WarpTheme,
    state: &ResponsiveState,
    on: bool,
    quick_open: bool,
) -> Box<dyn Element> {
    let color = if on {
        theme.accent()
    } else {
        theme.foreground()
    };
    let hover = fg_overlay(theme, 10);
    let pressed = theme.accent().with_opacity(25);
    let segment = |key: &'static str,
                   icon: Icon,
                   size: f32,
                   width: f32,
                   active: bool,
                   action: BrowserAction| {
        Hoverable::new(mouse_state(key, 0), move |mouse| {
            let glyph = Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_main_axis_alignment(MainAxisAlignment::Center)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(sized_icon(icon, color, size))
                .finish();
            let mut body = ConstrainedBox::new(glyph)
                .with_width(width)
                .with_height(28.)
                .finish();
            if active {
                body = Container::new(body).with_background(pressed).finish();
            } else if mouse.is_mouse_over_element() {
                body = Container::new(body).with_background(hover).finish();
            }
            body
        })
        .with_cursor(Cursor::PointingHand)
        .on_click(move |ctx, _, _| dispatch(ctx, action.clone()))
        .finish()
    };
    let button = Container::new(
        Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(segment(
                "responsive-toggle",
                Icon::Phone01,
                16.,
                26.,
                on,
                BrowserAction::ToggleResponsive,
            ))
            .with_child(segment(
                "responsive-quick",
                Icon::ChevronDown,
                10.,
                14.,
                on || quick_open,
                BrowserAction::ToggleResponsiveQuickMenu,
            ))
            .finish(),
    )
    .with_corner_radius(radius(4.))
    .finish();
    let mut anchor = Stack::new().with_child(button);
    if quick_open {
        anchor.add_positioned_overlay_child(
            quick_menu(appearance, theme, state, on),
            OffsetPositioning::offset_from_parent(
                vec2f(0., 6.),
                ParentOffsetBounds::WindowByPosition,
                ParentAnchor::BottomRight,
                ChildAnchor::TopRight,
            ),
        );
    }
    anchor.finish()
}

fn side_input(
    theme: &WarpTheme,
    editor: &ViewHandle<EditorView>,
    app: &AppContext,
) -> Box<dyn Element> {
    let border = if editor.is_focused(app) {
        theme.accent()
    } else {
        theme.outline()
    };
    ConstrainedBox::new(
        Container::new(ChildView::new(editor).finish())
            .with_background(theme.background())
            .with_border(Border::all(1.).with_border_fill(border))
            .with_corner_radius(radius(4.))
            .with_padding_left(6.)
            .with_padding_right(6.)
            .with_padding_top(4.)
            .finish(),
    )
    .with_width(SIDE_INPUT_WIDTH)
    .with_height(CONTROL_HEIGHT)
    .finish()
}

fn divider(theme: &WarpTheme) -> Box<dyn Element> {
    ConstrainedBox::new(
        Container::new(Flex::row().finish())
            .with_background(theme.outline())
            .finish(),
    )
    .with_width(1.)
    .with_height(16.)
    .finish()
}

pub(super) struct DeviceBarInputs<'a> {
    pub(super) width: &'a ViewHandle<EditorView>,
    pub(super) height: &'a ViewHandle<EditorView>,
}

/// Device bar below the address bar: preset, size, rotation, fit, density and close.
pub(super) fn device_bar(
    appearance: &Appearance,
    theme: &WarpTheme,
    state: &ResponsiveState,
    scale: Option<f32>,
    inputs: DeviceBarInputs<'_>,
    preset_menu_open: bool,
    app: &AppContext,
) -> Box<dyn Element> {
    let background = theme.surface_1();
    let main = theme.main_text_color(background);
    let hint = theme.hint_text_color(background);
    let preset_button = bar_button(
        theme,
        ("responsive-preset", 0),
        Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(6.)
            .with_child(label(appearance, state.preset_label(), 12., main))
            .with_child(sized_icon(Icon::ChevronDown, main, 12.))
            .finish(),
        true,
        preset_menu_open,
        BrowserAction::ToggleResponsiveMenu,
    );
    let mut preset_anchor = Stack::new().with_child(preset_button);
    if preset_menu_open {
        preset_anchor.add_positioned_overlay_child(
            preset_menu(appearance, theme, state),
            OffsetPositioning::offset_from_parent(
                vec2f(0., 4.),
                ParentOffsetBounds::WindowByPosition,
                ParentAnchor::BottomLeft,
                ChildAnchor::TopLeft,
            ),
        );
    }
    let fit = match scale {
        Some(scale) => format!("Ajustar · {}%", (scale * 100.).round()),
        None => "Ajustar".to_owned(),
    };
    let mut row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(preset_anchor.finish())
        .with_child(side_input(theme, inputs.width, app))
        .with_child(label(appearance, "×", 12., hint))
        .with_child(side_input(theme, inputs.height, app))
        .with_child(bar_button(
            theme,
            ("responsive-rotate", 0),
            sized_icon(Icon::RefreshCcw, main, 14.),
            false,
            false,
            BrowserAction::RotateResponsive,
        ))
        .with_child(divider(theme))
        .with_child(label(appearance, fit, 11., hint))
        .with_child(divider(theme))
        .with_child(label(appearance, "DPR", 11., hint));
    for dpr in DPR_CHOICES {
        row.add_child(bar_button(
            theme,
            ("responsive-dpr", u64::from(dpr)),
            mono(appearance, format!("{dpr}×"), 11., main),
            false,
            state.dpr == dpr,
            BrowserAction::ResponsiveDpr(dpr),
        ));
    }
    row.add_child(Expanded::new(1., Flex::row().finish()).finish());
    row.add_child(bar_button(
        theme,
        ("responsive-close", 0),
        sized_icon(Icon::X, main, 14.),
        false,
        false,
        BrowserAction::ToggleResponsive,
    ));
    ConstrainedBox::new(
        Container::new(row.finish())
            .with_background(background)
            .with_padding_left(12.)
            .with_padding_right(12.)
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish(),
    )
    .with_height(DEVICE_BAR_HEIGHT)
    .finish()
}

fn preset_menu(
    appearance: &Appearance,
    theme: &WarpTheme,
    state: &ResponsiveState,
) -> Box<dyn Element> {
    let mut column = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
    let entries = std::iter::once((None, "Responsivo".to_owned(), String::new())).chain(
        PRESETS.iter().enumerate().map(|(index, preset)| {
            (
                Some(index),
                preset.name.to_owned(),
                format!("{} × {}", preset.width, preset.height),
            )
        }),
    );
    for (row_index, (preset, name, size)) in entries.enumerate() {
        column.add_child(menu_row(
            appearance,
            theme,
            ("responsive-preset-item", row_index as u64),
            name,
            size,
            state.preset == preset,
            vec![
                BrowserAction::CloseResponsiveMenu,
                BrowserAction::ResponsivePreset(preset),
            ],
        ));
    }
    menu_panel(theme, column.finish(), BrowserAction::CloseResponsiveMenu)
}

/// One-click presets of the toolbar's split button, grouped by device class.
fn quick_menu(
    appearance: &Appearance,
    theme: &WarpTheme,
    state: &ResponsiveState,
    on: bool,
) -> Box<dyn Element> {
    let menu_background = theme.surface_2();
    let mut column = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
    for (group, presets) in QUICK_GROUPS {
        column.add_child(
            Container::new(label(
                appearance,
                group.to_uppercase(),
                10.,
                theme.hint_text_color(menu_background),
            ))
            .with_padding_left(14.)
            .with_padding_right(14.)
            .with_padding_top(6.)
            .with_padding_bottom(2.)
            .finish(),
        );
        for &index in presets {
            let preset = PRESETS[index];
            column.add_child(menu_row(
                appearance,
                theme,
                ("responsive-quick-item", index as u64),
                preset.name.to_owned(),
                format!("{} px", preset.width),
                on && state.preset == Some(index),
                vec![
                    BrowserAction::CloseResponsiveQuickMenu,
                    BrowserAction::ResponsiveQuick(index),
                ],
            ));
        }
    }
    if on {
        column.add_child(
            Container::new(
                ConstrainedBox::new(
                    Container::new(Flex::row().finish())
                        .with_background(theme.outline())
                        .finish(),
                )
                .with_height(1.)
                .finish(),
            )
            .with_margin_top(4.)
            .with_margin_bottom(4.)
            .finish(),
        );
        column.add_child(menu_row(
            appearance,
            theme,
            ("responsive-quick-off", 0),
            "Desligar modo responsivo".to_owned(),
            String::new(),
            false,
            vec![
                BrowserAction::CloseResponsiveQuickMenu,
                BrowserAction::ResponsiveOff,
            ],
        ));
    }
    menu_panel(
        theme,
        column.finish(),
        BrowserAction::CloseResponsiveQuickMenu,
    )
}

#[allow(clippy::too_many_arguments)]
fn menu_row(
    appearance: &Appearance,
    theme: &WarpTheme,
    key: (&'static str, u64),
    name: String,
    detail: String,
    selected: bool,
    actions: Vec<BrowserAction>,
) -> Box<dyn Element> {
    let menu_background = theme.surface_2();
    let highlight_fill = theme.accent_button_color();
    let highlighted_text = theme.main_text_color(menu_background.blend(&highlight_fill));
    let plain_text = theme.main_text_color(menu_background);
    let hint = theme.hint_text_color(menu_background);
    let family = appearance.ui_font_family();
    let mono_family = appearance.monospace_font_family();
    Hoverable::new(mouse_state(key.0, key.1), move |mouse| {
        let highlight = (selected || mouse.is_mouse_over_element()).then_some(highlight_fill);
        let color = if highlight.is_some() {
            highlighted_text
        } else {
            plain_text
        };
        let mut body = Container::new(
            Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(8.)
                .with_child(
                    Expanded::new(
                        1.,
                        Text::new_inline(name, family, 12.)
                            .with_color(color.into())
                            .soft_wrap(false)
                            .with_clip(ClipConfig::ellipsis())
                            .finish(),
                    )
                    .finish(),
                )
                .with_child(
                    Text::new_inline(detail, mono_family, 11.)
                        .with_color(if highlight.is_some() { color } else { hint }.into())
                        .soft_wrap(false)
                        .finish(),
                )
                .finish(),
        )
        .with_padding_left(14.)
        .with_padding_right(14.)
        .with_padding_top(5.)
        .with_padding_bottom(5.);
        if let Some(highlight) = highlight {
            body = body.with_background(highlight);
        }
        body.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| {
        for action in &actions {
            dispatch(ctx, action.clone());
        }
    })
    .finish()
}

fn menu_panel(
    theme: &WarpTheme,
    column: Box<dyn Element>,
    close: BrowserAction,
) -> Box<dyn Element> {
    let panel = ConstrainedBox::new(
        Container::new(column)
            .with_background(theme.surface_2())
            .with_border(Border::all(1.).with_border_fill(theme.outline()))
            .with_corner_radius(radius(5.))
            .with_padding_top(6.)
            .with_padding_bottom(6.)
            .with_drop_shadow(
                DropShadow::new_with_standard_offset_and_spread(ColorU::new(0, 0, 0, 102))
                    .with_offset(vec2f(0., 8.)),
            )
            .finish(),
    )
    .with_width(PRESET_MENU_WIDTH)
    .finish();
    let escape = close.clone();
    let panel = EventHandler::new(panel)
        .on_left_mouse_down(|_, _, _| DispatchEventResult::StopPropagation)
        .on_keydown(move |ctx, _, keystroke| {
            if keystroke.key.eq_ignore_ascii_case("escape") {
                dispatch(ctx, escape.clone());
                DispatchEventResult::StopPropagation
            } else {
                DispatchEventResult::PropagateToParent
            }
        })
        .with_always_handle()
        .finish();
    Dismiss::new(panel)
        .on_dismiss(move |ctx, _| dispatch(ctx, close.clone()))
        .prevent_interaction_with_other_elements()
        .dismiss_on_right_click()
        .finish()
}

/// Breakpoint ruler: the segment of the current width is highlighted and marked at that width,
/// chips set common widths.
pub(super) fn breakpoint_ruler(
    appearance: &Appearance,
    theme: &WarpTheme,
    state: &ResponsiveState,
) -> Box<dyn Element> {
    let background = theme.surface_1();
    let current = state.breakpoint();
    let mut segments = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(3.);
    // Mirrors the segments so the current width marker lands inside its own segment.
    let mut markers = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_spacing(3.);
    let mut range_start = 0.;
    for breakpoint in Breakpoint::ALL {
        let active = breakpoint == current;
        let (fill, border, color) = if active {
            (
                theme.accent().with_opacity(25),
                theme.accent(),
                theme.main_text_color(background),
            )
        } else {
            (
                fg_overlay(theme, 5),
                theme.outline(),
                theme.sub_text_color(background),
            )
        };
        let segment = Container::new(
            ConstrainedBox::new(
                Flex::row()
                    .with_main_axis_size(MainAxisSize::Max)
                    .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(
                        Shrinkable::new(1., label(appearance, breakpoint.label(), 11., color))
                            .finish(),
                    )
                    .with_child(
                        // The smaller monospace face centers above the label's optical center.
                        Container::new(mono(
                            appearance,
                            breakpoint.range_label(),
                            10.,
                            theme.hint_text_color(background),
                        ))
                        .with_padding_top(3.)
                        .finish(),
                    )
                    .finish(),
            )
            .with_height(SEGMENT_HEIGHT - 2.)
            .finish(),
        )
        .with_background(fill)
        .with_border(Border::all(1.).with_border_fill(border))
        .with_corner_radius(radius(4.))
        .with_padding_left(8.)
        .with_padding_right(8.)
        .finish();
        segments.add_child(Expanded::new(breakpoint.ruler_weight(), segment).finish());
        let marker_slot = if active {
            let share = ((state.width as f32 - range_start) / breakpoint.ruler_weight())
                .clamp(0.001, 0.999);
            Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_child(Expanded::new(share, Flex::row().finish()).finish())
                .with_child(
                    ConstrainedBox::new(Rect::new().with_background(theme.accent()).finish())
                        .with_width(2.)
                        .with_height(SEGMENT_HEIGHT)
                        .finish(),
                )
                .with_child(Expanded::new(1. - share, Flex::row().finish()).finish())
                .finish()
        } else {
            Flex::row().finish()
        };
        markers.add_child(Expanded::new(breakpoint.ruler_weight(), marker_slot).finish());
        range_start += breakpoint.ruler_weight();
    }
    let mut ruler = Stack::new().with_child(segments.finish());
    ruler.add_child(
        ConstrainedBox::new(markers.finish())
            .with_height(SEGMENT_HEIGHT)
            .finish(),
    );
    let mut chips = Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(6.);
    for width in WIDTH_CHIPS {
        chips.add_child(bar_button(
            theme,
            ("responsive-width-chip", u64::from(width)),
            mono(
                appearance,
                width.to_string(),
                11.,
                theme.main_text_color(background),
            ),
            true,
            state.width == width,
            BrowserAction::ResponsiveWidth(width),
        ));
    }
    chips.add_child(
        Container::new(label(
            appearance,
            "Atalho Ctrl+Shift+M",
            10.,
            theme.hint_text_color(background),
        ))
        .with_margin_left(8.)
        .finish(),
    );
    Container::new(
        Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(6.)
            .with_child(ruler.finish())
            .with_child(chips.finish())
            .finish(),
    )
    .with_background(background)
    .with_padding_left(12.)
    .with_padding_right(12.)
    .with_padding_top(8.)
    .with_padding_bottom(8.)
    .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
    .finish()
}

type ScaleCallback = Rc<dyn Fn(f32)>;

/// Lays out its child at the responsive viewport scaled to fit, centered in the space it gets.
/// The page scale is reported on every paint so the page's device metrics can follow it.
pub(super) struct FitStage {
    child: Box<dyn Element>,
    state: ResponsiveState,
    on_scale: ScaleCallback,
    fit_scale: f32,
    size: Option<Vector2F>,
    origin: Option<Point>,
    child_offset: Vector2F,
}

impl FitStage {
    pub(super) fn new(
        child: Box<dyn Element>,
        state: ResponsiveState,
        on_scale: impl Fn(f32) + 'static,
    ) -> Self {
        Self {
            child,
            state,
            on_scale: Rc::new(on_scale),
            fit_scale: 1.,
            size: None,
            origin: None,
            child_offset: Vector2F::zero(),
        }
    }
}

impl Element for FitStage {
    fn layout(
        &mut self,
        constraint: SizeConstraint,
        ctx: &mut LayoutContext,
        app: &AppContext,
    ) -> Vector2F {
        let mut size = constraint.max;
        if !size.x().is_finite() {
            size.set_x(constraint.min.x().max(self.state.width as f32));
        }
        if !size.y().is_finite() {
            size.set_y(constraint.min.y().max(self.state.height as f32));
        }
        let stage = RectF::new(Vector2F::zero(), size);
        let fitted = self.state.fitted_rect(stage);
        self.child
            .layout(SizeConstraint::strict(fitted.size()), ctx, app);
        self.child_offset = fitted.origin();
        self.size = Some(size);
        self.fit_scale = self.state.fit_scale(stage);
        size
    }

    fn after_layout(&mut self, ctx: &mut AfterLayoutContext, app: &AppContext) {
        self.child.after_layout(ctx, app);
    }

    fn paint(&mut self, origin: Vector2F, ctx: &mut PaintContext, app: &AppContext) {
        self.origin = Some(Point::from_vec2f(origin, ctx.scene.z_index()));
        // With its device scale factor overridden, the page is drawn at the emulation scale in
        // physical pixels, so the fit must also cover the window's scale (125% DPI, app zoom).
        (self.on_scale)(self.fit_scale * ctx.scene.scale_factor());
        self.child.paint(origin + self.child_offset, ctx, app);
    }

    fn size(&self) -> Option<Vector2F> {
        self.size
    }

    fn origin(&self) -> Option<Point> {
        self.origin
    }

    fn dispatch_event(
        &mut self,
        event: &DispatchedEvent,
        ctx: &mut EventContext,
        app: &AppContext,
    ) -> bool {
        self.child.dispatch_event(event, ctx, app)
    }
}
