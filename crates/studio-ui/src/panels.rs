//! Dockable contextual panels (`Propiedades`, `Lista Color-Objeto`, `Aros`) and Color Palette bar.

use core_geom::{BaselineKind, BooleanOpKind, FabricKind};
use iced::border;
use iced::widget::{button, column, container, row, scrollable, slider, text, text_input};
use iced::{Alignment, Color, Element, Length};
use smart_assist::{CopilotPrediction, PredictionSource};

use crate::digitizing::{DigitizedShape, ObjectStitchType};
use crate::hoops::{HoopPreset, STANDARD_HOOPS};
use crate::renderer::THREAD_COLORS;

/// UI messages emitted by contextual panels and the color palette.
#[derive(Debug, Clone)]
pub enum PanelMsg {
    SelectShape(usize),
    ToggleVisible(usize),
    ToggleLocked(usize),
    MoveUp(usize),
    MoveDown(usize),
    ToggleGroupSelected,
    SetObjectStitchType(ObjectStitchType),
    SetDensity(f64),
    SetAngle(f64),
    SetSatinWidth(f64),
    SetPullComp(f64),
    ToggleUnderlay,
    SelectColor(usize),
    SelectHoop(HoopPreset),
    SelectFabric(FabricKind),
    ApplyCopilotSuggestion,
    AutoHoop,
    AutoStartEnd,
    ApplyBoolean(BooleanOpKind),
    KnifeCutSelected,
    LetterTextChanged(String),
    LetterBaselineChanged(BaselineKind),
    LetterHeightChanged(f64),
    GenerateLettering,
}

/// Renders the dockable right sidebar containing Hoops, Copilot HUD, Tools, Properties, and Color-Object List.
#[allow(clippy::too_many_arguments)]
pub fn view_side_panel<'a, M>(
    shapes: &'a [DigitizedShape],
    selected: Option<usize>,
    active_hoop: HoopPreset,
    active_fabric: FabricKind,
    copilot: Option<&'a CopilotPrediction>,
    audit_warnings: &'a [String],
    letter_text: &'a str,
    letter_baseline: BaselineKind,
    letter_height_mm: f64,
    map_msg: fn(PanelMsg) -> M,
) -> Element<'a, M>
where
    M: Clone + 'a,
{
    let hoops_section = view_hoops_section(active_hoop, active_fabric, map_msg);
    let copilot_section = view_copilot_hud(copilot, audit_warnings, map_msg);
    let tools_section =
        view_booleans_and_lettering(letter_text, letter_baseline, letter_height_mm, map_msg);
    let props_section = view_properties_section(selected.and_then(|i| shapes.get(i)), map_msg);
    let list_section = view_color_object_list(shapes, selected, map_msg);

    let panel = column![
        hoops_section,
        copilot_section,
        tools_section,
        props_section,
        list_section
    ]
    .spacing(12)
    .width(Length::Fill);

    container(scrollable(panel).height(Length::Fill))
        .width(Length::Fixed(285.0))
        .height(Length::Fill)
        .padding(10)
        .into()
}

/// Renders the bottom thread color palette strip.
pub fn view_color_palette<'a, M>(active_color: usize, map_msg: fn(PanelMsg) -> M) -> Element<'a, M>
where
    M: Clone + 'a,
{
    let mut swatches = row![text("Palette:").size(12)]
        .spacing(6)
        .align_y(Alignment::Center);
    for (idx, &color) in THREAD_COLORS.iter().enumerate() {
        let active = idx == active_color;
        let btn = button(text(format!("{}", idx + 1)).size(11))
            .width(Length::Fixed(28.0))
            .style(move |_theme, _status| button::Style {
                background: Some(color.into()),
                text_color: Color::from_rgb(0.06, 0.06, 0.08),
                border: border::Border {
                    color: if active {
                        Color::WHITE
                    } else {
                        Color::from_rgba(1.0, 1.0, 1.0, 0.25)
                    },
                    width: if active { 2.0 } else { 1.0 },
                    radius: 4.0.into(),
                },
                ..button::Style::default()
            })
            .on_press(map_msg(PanelMsg::SelectColor(idx)));
        swatches = swatches.push(btn);
    }

    container(swatches)
        .padding([4, 10])
        .width(Length::Fill)
        .into()
}

fn view_hoops_section<'a, M>(
    active_hoop: HoopPreset,
    active_fabric: FabricKind,
    map_msg: fn(PanelMsg) -> M,
) -> Element<'a, M>
where
    M: Clone + 'a,
{
    let mut preset_row = row![].spacing(4);
    for hoop in STANDARD_HOOPS {
        let label = if hoop == active_hoop {
            format!("{}*", hoop.width_mm as u32)
        } else {
            format!("{}", hoop.width_mm as u32)
        };
        preset_row = preset_row
            .push(button(text(label).size(11)).on_press(map_msg(PanelMsg::SelectHoop(hoop))));
    }

    let fabric_btn = |kind: FabricKind, lbl: &str| {
        let txt = if kind == active_fabric {
            format!("{lbl}*")
        } else {
            lbl.to_string()
        };
        button(text(txt).size(10)).on_press(map_msg(PanelMsg::SelectFabric(kind)))
    };

    column![
        text(format!("Aro: {}", active_hoop.name)).size(13),
        preset_row,
        row![
            button(text("Aro Auto").size(11)).on_press(map_msg(PanelMsg::AutoHoop)),
            button(text("Inicio/Fin Auto").size(11)).on_press(map_msg(PanelMsg::AutoStartEnd)),
        ]
        .spacing(6),
        text(format!("Tela: {:?}", active_fabric)).size(12),
        row![
            fabric_btn(FabricKind::Cotton, "Alg"),
            fabric_btn(FabricKind::Pique, "Piqué"),
            fabric_btn(FabricKind::Fleece, "Polar"),
            fabric_btn(FabricKind::CapBuckram, "Gorra"),
        ]
        .spacing(4),
    ]
    .spacing(6)
    .into()
}

fn view_copilot_hud<'a, M>(
    copilot: Option<&'a CopilotPrediction>,
    audit_warnings: &'a [String],
    map_msg: fn(PanelMsg) -> M,
) -> Element<'a, M>
where
    M: Clone + 'a,
{
    let mut col = column![text("Copiloto IA (Local)").size(13)].spacing(4);

    if let Some(pred) = copilot {
        let src = match pred.source {
            PredictionSource::PhysicalPrior => "Prior físico",
            PredictionSource::AdaptiveLocal => "Modelo adaptativo",
        };
        col = col
            .push(text(format!("{src} ({} muestras)", pred.sample_count)).size(11))
            .push(
                text(format!(
                    "Pull: {:.2} mm | Paso: {:.2} | UL: {}",
                    pred.snapshot.pull_comp_mm,
                    pred.snapshot.density_value,
                    pred.snapshot.underlay_layers
                ))
                .size(11),
            )
            .push(
                button(text("[Tab] Aplicar Ghost").size(11))
                    .on_press(map_msg(PanelMsg::ApplyCopilotSuggestion)),
            );
    } else {
        col = col.push(text("Digitaliza un objeto para ver sugerencia.").size(11));
    }

    for warn in audit_warnings.iter().take(2) {
        col = col.push(
            text(format!("! {warn}"))
                .size(10)
                .color(Color::from_rgb(0.98, 0.72, 0.25)),
        );
    }

    container(col)
        .padding(8)
        .width(Length::Fill)
        .style(|_theme| container::Style {
            background: Some(Color::from_rgba(0.10, 0.16, 0.20, 0.75).into()),
            border: border::Border {
                color: Color::from_rgba(0.18, 0.85, 0.82, 0.40),
                width: 1.0,
                radius: 6.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

fn view_booleans_and_lettering<'a, M>(
    letter_text: &'a str,
    letter_baseline: BaselineKind,
    letter_height_mm: f64,
    map_msg: fn(PanelMsg) -> M,
) -> Element<'a, M>
where
    M: Clone + 'a,
{
    let base_btn = |b: BaselineKind, lbl: &str| {
        let active = matches!(
            (b, letter_baseline),
            (BaselineKind::Straight, BaselineKind::Straight)
                | (BaselineKind::Arc { .. }, BaselineKind::Arc { .. })
                | (BaselineKind::Circle { .. }, BaselineKind::Circle { .. })
        );
        let txt = if active {
            format!("{lbl}*")
        } else {
            lbl.to_string()
        };
        button(text(txt).size(10)).on_press(map_msg(PanelMsg::LetterBaselineChanged(b)))
    };

    let h_btn = |h: f64| {
        let txt = if (letter_height_mm - h).abs() < 0.5 {
            format!("{h:.0}*")
        } else {
            format!("{h:.0}")
        };
        button(text(txt).size(10)).on_press(map_msg(PanelMsg::LetterHeightChanged(h)))
    };

    column![
        text("Booleanas (2 últimos obj)").size(12),
        row![
            button(text("Soldar").size(10))
                .on_press(map_msg(PanelMsg::ApplyBoolean(BooleanOpKind::Weld))),
            button(text("Aplanar").size(10))
                .on_press(map_msg(PanelMsg::ApplyBoolean(BooleanOpKind::Flatten))),
            button(text("Excluir").size(10))
                .on_press(map_msg(PanelMsg::ApplyBoolean(BooleanOpKind::Exclude))),
        ]
        .spacing(4),
        row![
            button(text("SinTrasl").size(10)).on_press(map_msg(PanelMsg::ApplyBoolean(
                BooleanOpKind::RemoveOverlaps
            ))),
            button(text("Cuchillo").size(10)).on_press(map_msg(PanelMsg::KnifeCutSelected)),
        ]
        .spacing(4),
        text("Tipografía (Lettering)").size(12),
        row![
            text_input("Texto...", letter_text)
                .on_input(move |s| map_msg(PanelMsg::LetterTextChanged(s)))
                .size(12)
                .width(Length::Fill),
            button(text("+ Texto").size(11)).on_press(map_msg(PanelMsg::GenerateLettering)),
        ]
        .spacing(4),
        row![
            base_btn(BaselineKind::Straight, "Recta"),
            base_btn(BaselineKind::Arc { radius_mm: 28.0 }, "Arco"),
            base_btn(BaselineKind::Circle { radius_mm: 24.0 }, "Círculo"),
            h_btn(8.0),
            h_btn(14.0),
            h_btn(22.0),
        ]
        .spacing(3),
    ]
    .spacing(5)
    .into()
}

fn view_properties_section<'a, M>(
    shape: Option<&'a DigitizedShape>,
    map_msg: fn(PanelMsg) -> M,
) -> Element<'a, M>
where
    M: Clone + 'a,
{
    let Some(s) = shape else {
        return column![
            text("Propiedades").size(13),
            text("Selecciona o digitaliza un objeto.").size(11),
        ]
        .spacing(4)
        .into();
    };

    let type_btn = |st: ObjectStitchType, name: &str| {
        let lbl = if s.stitch_type == st {
            format!("{name}*")
        } else {
            name.to_string()
        };
        button(text(lbl).size(11)).on_press(map_msg(PanelMsg::SetObjectStitchType(st)))
    };

    let mut col = column![
        text(format!("Propiedades (Obj #{})", s.id)).size(13),
        row![
            type_btn(ObjectStitchType::Run, "Run"),
            type_btn(ObjectStitchType::TripleRun, "Triple"),
            type_btn(ObjectStitchType::Satin, "Satin"),
            type_btn(ObjectStitchType::Tatami, "Tatami"),
        ]
        .spacing(4),
        text(format!("Densidad / Paso: {:.2} mm", s.density_mm)).size(11),
        slider(0.25..=1.20, s.density_mm, move |v| {
            map_msg(PanelMsg::SetDensity(v))
        })
        .step(0.02),
        text(format!("Ángulo: {:.0}°", s.stitch_angle_deg)).size(11),
        slider(
            0.0..=180.0,
            s.stitch_angle_deg.rem_euclid(180.0),
            move |v| { map_msg(PanelMsg::SetAngle(v)) }
        )
        .step(5.0),
        text(format!("Pull Comp: {:.2} mm", s.pull_comp_mm)).size(11),
        slider(0.0..=0.60, s.pull_comp_mm, move |v| {
            map_msg(PanelMsg::SetPullComp(v))
        })
        .step(0.05),
    ]
    .spacing(4);

    if s.stitch_type == ObjectStitchType::Satin {
        col = col
            .push(text(format!("Ancho Satén: {:.1} mm", s.satin_width_mm)).size(11))
            .push(
                slider(1.0..=10.0, s.satin_width_mm, move |v| {
                    map_msg(PanelMsg::SetSatinWidth(v))
                })
                .step(0.2),
            );
    }

    let ul_lbl = if s.underlay_enabled {
        "Underlay: ON"
    } else {
        "Underlay: OFF"
    };
    col = col.push(button(text(ul_lbl).size(11)).on_press(map_msg(PanelMsg::ToggleUnderlay)));
    col.into()
}

fn view_color_object_list<'a, M>(
    shapes: &'a [DigitizedShape],
    selected: Option<usize>,
    map_msg: fn(PanelMsg) -> M,
) -> Element<'a, M>
where
    M: Clone + 'a,
{
    let mut col = column![
        row![
            text(format!("Color-Objeto ({})", shapes.len())).size(13),
            button(text("Agrupar/Des").size(11)).on_press(map_msg(PanelMsg::ToggleGroupSelected)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(6);

    for (idx, s) in shapes.iter().enumerate() {
        let is_sel = selected == Some(idx);
        let swatch = THREAD_COLORS[s.color_index % THREAD_COLORS.len()];
        let vis = if s.visible { "V" } else { "-" };
        let lck = if s.locked { "L" } else { "U" };
        let grp = s.group_id.map_or_else(String::new, |g| format!(" G{g}"));
        let title = format!(
            "{}#{}{} {:?}",
            if is_sel { ">" } else { "" },
            s.id,
            grp,
            s.stitch_type
        );

        let item = row![
            button(text(" ").size(11))
                .width(Length::Fixed(16.0))
                .style(move |_, _| button::Style {
                    background: Some(swatch.into()),
                    ..button::Style::default()
                })
                .on_press(map_msg(PanelMsg::SelectShape(idx))),
            button(text(title).size(11))
                .width(Length::Fill)
                .on_press(map_msg(PanelMsg::SelectShape(idx))),
            button(text(vis).size(10)).on_press(map_msg(PanelMsg::ToggleVisible(idx))),
            button(text(lck).size(10)).on_press(map_msg(PanelMsg::ToggleLocked(idx))),
            button(text("^").size(10)).on_press(map_msg(PanelMsg::MoveUp(idx))),
            button(text("v").size(10)).on_press(map_msg(PanelMsg::MoveDown(idx))),
        ]
        .spacing(3)
        .align_y(Alignment::Center);

        col = col.push(item);
    }

    col.into()
}
