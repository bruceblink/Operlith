//! 容器资源导航的按钮、图标列与选中状态。

use super::*;
use gpui_kit::component::button::ButtonCustomVariant;

pub(super) fn resource_button(
    section: ContainerSection,
    selected: ContainerSection,
    cx: &mut Context<ContainerView>,
) -> AnyElement {
    resource_button_with_width(section, selected, true, cx)
}

pub(super) fn compact_resource_button(
    section: ContainerSection,
    selected: ContainerSection,
    cx: &mut Context<ContainerView>,
) -> AnyElement {
    resource_button_with_width(section, selected, false, cx)
}

fn resource_button_with_width(
    section: ContainerSection,
    selected: ContainerSection,
    full_width: bool,
    cx: &mut Context<ContainerView>,
) -> AnyElement {
    let palette = operlith_ui::pulse_ui::pulse_palette(cx);
    let id = match section {
        ContainerSection::Overview => "container-resource-overview",
        ContainerSection::Containers => "container-resource-containers",
        ContainerSection::Images => "container-resource-images",
        ContainerSection::Networks => "container-resource-networks",
        ContainerSection::Volumes => "container-resource-volumes",
        ContainerSection::Logs => "container-resource-logs",
        ContainerSection::Registry => "container-resource-registry",
    };
    let label = operlith_ui::workbench::workbench_navigation_label_with_icon(
        section.label(),
        Some(section.icon()),
        format!("{id}-label"),
    )
    .when(full_width, |label| label.w_full());
    operlith_ui::clickable_button(id)
        .custom(
            ButtonCustomVariant::new(cx)
                .hover(palette.raised)
                .active(palette.selected),
        )
        .small()
        .flex_none()
        .debug_selector(move || id.into())
        .accessibility_label(section.label())
        .child(label)
        .selected(section == selected)
        .when(full_width, |button| button.w_full())
        .when(section == selected, |button| button.bg(palette.selected))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select_section(section, cx)))
        .into_any_element()
}
