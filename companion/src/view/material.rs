//! Material 3 baseline dark color roles.
use super::*;
use gpui_component::button::ButtonCustomVariant;

pub(super) const SURFACE: u32 = 0x141218;
pub(super) const LOW: u32 = 0x1d1b20;
pub(super) const CONTAINER: u32 = 0x211f26;
pub(super) const HIGH: u32 = 0x2b2930;
pub(super) const HIGHEST: u32 = 0x36343b;
pub(super) const ON_SURFACE: u32 = 0xe6e0e9;
pub(super) const MUTED: u32 = 0xcac4d0;
pub(super) const RULE: u32 = 0x49454f;
pub(super) const ERROR: u32 = 0xf2b8b5;

pub(crate) fn apply(theme: &mut Theme) {
    theme.font_family = "Segoe UI".into();
    theme.radius = px(10.);
    theme.radius_lg = px(24.);
    theme.shadow = false;
    let c = &mut theme.colors;
    c.background = rgb(SURFACE).into();
    c.foreground = rgb(ON_SURFACE).into();
    c.popover = rgb(HIGH).into();
    c.popover_foreground = c.foreground;
    c.border = rgb(RULE).into();
    c.input = rgb(0x938f99).into();
    c.muted = rgb(HIGHEST).into();
    c.muted_foreground = rgb(MUTED).into();
    c.primary = rgb(0xd0bcff).into();
    c.primary_foreground = rgb(0x381e72).into();
    c.primary_hover = c.primary.blend(white().opacity(0.09));
    c.primary_active = c.primary.blend(c.primary_foreground.opacity(0.12));
    c.secondary = rgb(0x4a4458).into();
    c.secondary_foreground = rgb(0xe8def8).into();
    c.secondary_hover = c.secondary.blend(c.secondary_foreground.opacity(0.08));
    c.secondary_active = c.secondary.blend(c.secondary_foreground.opacity(0.12));
    c.accent = rgb(HIGHEST).into();
    c.accent_foreground = c.foreground;
    c.ring = c.primary;
    c.slider_bar = c.primary;
    c.slider_thumb = c.primary;
    c.danger = rgb(ERROR).into();
    c.danger_foreground = rgb(0x601410).into();
    c.danger_hover = c.danger.blend(white().opacity(0.08));
    c.danger_active = c.danger.blend(c.danger_foreground.opacity(0.12));
}

pub(super) fn tonal(cx: &App) -> ButtonCustomVariant {
    let c = cx.theme();
    ButtonCustomVariant::new(cx)
        .color(c.secondary)
        .foreground(c.secondary_foreground)
        .hover(c.secondary_hover)
        .active(c.secondary_active)
}

pub(super) fn tab(cx: &App, selected: bool) -> ButtonCustomVariant {
    let color = if selected {
        cx.theme().primary
    } else {
        rgb(MUTED).into()
    };
    ButtonCustomVariant::new(cx)
        .foreground(color)
        .hover(color.opacity(0.08))
        .active(color.opacity(0.12))
}

pub(super) fn brand(cx: &App) -> Div {
    h_flex()
        .size(px(36.))
        .rounded(px(12.))
        .justify_center()
        .gap(px(3.))
        .bg(cx.theme().primary)
        .children([9., 21., 15., 7.].into_iter().map(|h| {
            div()
                .w(px(3.))
                .h(px(h))
                .rounded_full()
                .bg(cx.theme().primary_foreground)
        }))
}
