//! Shared planet controls for the viewer and Orbit Workshop.
use bevy::{prelude::*, ui::UiGlobalTransform};
use bevy_planet_engine::{AtmosphereHeight, LodSettings, Preset, World};

const WIDTH: f32 = 306.;
const MINT: Color = Color::srgb(0.43, 0.91, 0.79);
const MUTED: Color = Color::srgb(0.64, 0.73, 0.82);
const INK: Color = Color::srgb(0.04, 0.07, 0.1);
const SWATCHES: [u32; 10] = [
    0x5eafff, 0x91f6ff, 0x39ffd3, 0x98ff52, 0xfbe853, 0xff9a48, 0xff512c, 0xff428b, 0xe457ff,
    0x845cff,
];

pub trait Editable: Resource<Mutability = bevy::ecs::component::Mutable> {
    fn world(&self) -> World;
    fn apply(&mut self, world: World);
    fn showing(&self) -> bool;
    fn seconds(&self) -> f32;
    fn toggle(&mut self);
}

pub fn over_panel(window: &Window) -> bool {
    window
        .cursor_position()
        .is_some_and(|p| p.x >= window.width() - WIDTH - 18.)
}

#[derive(Component)]
pub struct Panel;
#[derive(Component, Copy, Clone)]
pub enum Setting {
    Terrain,
    Palette,
    Sea,
    Relief,
    Frequency,
    Roughness,
    Temperature,
    Moisture,
    Sky,
    Density,
    Clouds,
    Wind,
    Storms,
    Speed,
    Haze,
    Radius,
    AirMode,
    AirHeight,
    WaveWind,
    Tides,
    Runoff,
    Levels,
}
#[derive(Component, Copy, Clone)]
pub enum Choice {
    Load(Preset),
    Sky(u32),
    Adjust(Setting, i32),
    Close,
}

impl Choice {
    pub fn change(self, w: &mut World, lod: &mut LodSettings, seconds: f32) {
        let height = w.atmosphere().height_m;
        let p = &mut w.profile;
        match self {
            Self::Close => {}
            Self::Load(preset) => {
                let next = preset.world(w.seed);
                w.profile = next.profile;
                w.sea_level = next.sea_level;
            }
            Self::Sky(hex) => p.sky = hex,
            Self::Adjust(setting, step) => {
                use Setting::*;
                let d = step as f32;
                let shift =
                    |i: usize, len: usize| (i as i32 + step).rem_euclid(len as i32) as usize;
                match setting {
                    Terrain => {
                        let all = bevy_planet_engine::Terrain::ALL;
                        p.terrain = all[shift(p.terrain as usize, all.len())];
                    }
                    Palette => {
                        p.palette = Preset::ALL[shift(p.palette as usize, Preset::ALL.len())]
                    }
                    Sea => w.sea_level = (w.sea_level + 0.001 * d).clamp(-0.02, 0.02),
                    Relief => p.relief = (p.relief + 0.1 * d).clamp(0.1, 2.),
                    Frequency => p.frequency = (p.frequency + 0.1 * d).clamp(0.35, 3.5),
                    Roughness => p.roughness = (p.roughness + 0.1 * d).clamp(0., 2.),
                    Temperature => p.temperature = (p.temperature + 0.05 * d).clamp(-1., 1.),
                    Moisture => p.moisture = (p.moisture + 0.05 * d).clamp(-1., 1.),
                    Density => p.density = (p.density + 0.1 * d).clamp(0., 3.),
                    Wind => {
                        p.weather
                            .set_rates(seconds, p.weather.speed, p.weather.wind + 0.25 * d)
                    }
                    Speed => {
                        p.weather
                            .set_rates(seconds, p.weather.speed + 0.25 * d, p.weather.wind)
                    }
                    Storms => p.weather.storms = (p.weather.storms + 0.1 * d).clamp(0., 2.),
                    AirMode => {
                        p.atmosphere_height = match p.atmosphere_height {
                            AtmosphereHeight::Automatic => {
                                AtmosphereHeight::Explicit { height_m: height }
                            }
                            AtmosphereHeight::Explicit { .. } => AtmosphereHeight::Automatic,
                        }
                    }
                    AirHeight => {
                        p.atmosphere_height = AtmosphereHeight::Explicit {
                            height_m: (height + d * 1000.).max(0.),
                        };
                    }
                    Radius => {
                        let scales = [
                            20_000.,
                            50_000.,
                            100_000.,
                            250_000.,
                            500_000.,
                            1_000_000.,
                            3_000_000.,
                            6_371_000.,
                            10_000_000.,
                            20_000_000.,
                        ];
                        let radius = p.physics.radius_m;
                        p.physics.radius_m = if step > 0 {
                            scales.into_iter().find(|r| *r > radius)
                        } else {
                            scales.into_iter().rev().find(|r| *r < radius)
                        }
                        .unwrap_or(radius);
                    }
                    WaveWind => p.water.wind_m_s = (p.water.wind_m_s + 2. * d).clamp(0., 32.),
                    Tides => p.water.tides = (p.water.tides + 0.5 * d).clamp(0., 5.),
                    Runoff => p.water.runoff = (p.water.runoff + 0.25 * d).clamp(0., 3.),
                    Haze => p.weather.haze = (p.weather.haze + 0.1 * d).clamp(0., 3.),
                    Clouds => p.clouds = (p.clouds + 0.1 * d).clamp(0., 2.),
                    Levels => lod.levels = lod.levels.saturating_add_signed(step as i8).min(10),
                    Sky => {}
                }
            }
        }
    }
}

impl Setting {
    fn value(self, w: World, lod: &LodSettings) -> String {
        let p = w.profile;
        match self {
            Self::Terrain => format!("{:?}", p.terrain),
            Self::Palette => format!("{:?}", p.palette),
            Self::Sea => format!("{:+.1}%", w.sea_level * 100.),
            Self::Relief => format!("{:.2}", p.relief),
            Self::Frequency => format!("{:.2}", p.frequency),
            Self::Roughness => format!("{:.2}", p.roughness),
            Self::Temperature => format!("{:+.2}", p.temperature),
            Self::Moisture => format!("{:+.2}", p.moisture),
            Self::Density => format!("{:.2}", p.density),
            Self::Clouds => format!("{:.2}", p.clouds),
            Self::Wind => format!("{:+.2}", p.weather.wind),
            Self::Speed => format!("{:.2}x", p.weather.speed),
            Self::Storms => format!("{:.1}", p.weather.storms),
            Self::AirMode => match p.atmosphere_height {
                AtmosphereHeight::Automatic => "Automatic",
                AtmosphereHeight::Explicit { .. } => "Explicit",
            }
            .into(),
            Self::AirHeight => format!("{:.0} m", w.atmosphere().height_m),
            Self::Radius => format!("{:.0} km", p.physics.radius_m / 1000.),
            Self::WaveWind => format!("{:.0} m/s", p.water.wind_m_s),
            Self::Tides => format!("{:.1}x", p.water.tides),
            Self::Runoff => format!("{:.2}x", p.water.runoff),
            Self::Haze => format!("{:.1}", p.weather.haze),
            Self::Levels => {
                if lod.levels == 0 {
                    "Off".into()
                } else {
                    format!("{} levels", lod.levels)
                }
            }
            Self::Sky => format!("#{:06X}", p.sky),
        }
    }
}

fn row(c: &mut Commands, parent: Entity) -> Entity {
    c.spawn((
        ChildOf(parent),
        Node {
            width: percent(100),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            column_gap: px(4),
            ..default()
        },
    ))
    .id()
}
fn label(c: &mut Commands, parent: Entity, text: &str, size: f32, color: Color) -> Entity {
    c.spawn((
        ChildOf(parent),
        Text::new(text),
        TextColor(color),
        TextFont::from_font_size(size),
    ))
    .id()
}
fn button(c: &mut Commands, parent: Entity, title: &str, width: f32, choice: Choice) {
    let id = c
        .spawn((
            ChildOf(parent),
            choice,
            Node {
                width: px(width),
                height: px(24),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border_radius: BorderRadius::all(px(5)),
                ..default()
            },
            BackgroundColor(INK),
        ))
        .id();
    if !title.is_empty() {
        label(c, id, title, 13., Color::WHITE);
    }
}

pub fn setup(mut c: Commands) {
    use Setting::*;
    let panel = c
        .spawn((
            Panel,
            Node {
                position_type: PositionType::Absolute,
                top: px(50),
                right: px(14),
                width: px(WIDTH),
                padding: UiRect::all(px(16)),
                display: Display::None,
                flex_direction: FlexDirection::Column,
                row_gap: px(2),
                border_radius: BorderRadius::all(px(12)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.025, 0.045, 0.075, 0.96)),
        ))
        .id();
    let head = row(&mut c, panel);
    label(&mut c, head, "Planet generator", 18., Color::WHITE);
    button(&mut c, head, "Close G", 69., Choice::Close);
    label(&mut c, panel, "STARTING WORLD", 12., MINT);
    for group in Preset::ALL.chunks(3) {
        let r = row(&mut c, panel);
        for &preset in group {
            button(&mut c, r, &format!("{preset:?}"), 88., Choice::Load(preset));
        }
    }
    for (section, items) in [
        (
            "SURFACE",
            &[
                ("World radius", Radius),
                ("Terrain", Terrain),
                ("Sea level", Sea),
                ("Relief", Relief),
                ("Frequency", Frequency),
                ("Roughness", Roughness),
            ][..],
        ),
        (
            "BIOMES",
            &[
                ("Palette", Palette),
                ("Temperature", Temperature),
                ("Moisture", Moisture),
            ][..],
        ),
        (
            "ATMOSPHERE",
            &[
                ("Mode", AirMode),
                ("Height", AirHeight),
                ("Density", Density),
                ("Haze", Haze),
            ][..],
        ),
        (
            "WEATHER",
            &[
                ("Clouds", Clouds),
                ("Wind", Wind),
                ("Storms", Storms),
                ("Speed", Speed),
            ][..],
        ),
        (
            "WATER",
            &[("Sea wind", WaveWind), ("Tides", Tides), ("Runoff", Runoff)][..],
        ),
        ("DETAIL", &[("Geometry", Levels)][..]),
    ] {
        let header = row(&mut c, panel);
        label(&mut c, header, section, 12., MINT);
        if section == "ATMOSPHERE" {
            let id = label(&mut c, header, "", 13., Color::WHITE);
            c.entity(id).insert(Sky);
            let r = row(&mut c, panel);
            for sky in SWATCHES {
                button(&mut c, r, "", 23., Choice::Sky(sky));
            }
        }
        for &(name, setting) in items {
            let r = row(&mut c, panel);
            let caption = label(&mut c, r, name, 14., MUTED);
            c.entity(caption).insert(Node {
                width: px(108),
                ..default()
            });
            button(&mut c, r, "-", 28., Choice::Adjust(setting, -1));
            let value = label(&mut c, r, "", 14., Color::WHITE);
            c.entity(value).insert(setting);
            button(&mut c, r, "+", 28., Choice::Adjust(setting, 1));
        }
    }
}

pub fn update<W: Editable>(
    mut target: ResMut<W>,
    mut lod: ResMut<LodSettings>,
    window: Single<&Window>,
    (keys, mouse): (Res<ButtonInput<KeyCode>>, Res<ButtonInput<MouseButton>>),
    mut panel: Single<&mut Node, With<Panel>>,
    mut buttons: Query<(
        &Choice,
        &ComputedNode,
        &UiGlobalTransform,
        &mut BackgroundColor,
    )>,
    mut values: Query<(&Setting, &mut Text)>,
) {
    if keys.just_pressed(KeyCode::KeyG) {
        target.toggle();
    }
    let cursor = window.physical_cursor_position();
    if target.showing() {
        for (choice, node, t, mut bg) in &mut buttons {
            let hover = cursor.is_some_and(|p| node.contains_point(*t, p));
            if hover && mouse.just_pressed(MouseButton::Left) {
                if matches!(choice, Choice::Close) {
                    target.toggle();
                    break;
                }
                let mut world = target.world();
                choice.change(&mut world, &mut lod, target.seconds());
                if world != target.world() {
                    target.apply(world);
                }
            }
            bg.0 = match choice {
                Choice::Sky(rgb) if !hover => {
                    Color::srgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, *rgb as u8)
                }
                Choice::Sky(_) => Color::WHITE,
                _ if hover => Color::srgb(0.19, 0.35, 0.43),
                Choice::Load(preset)
                    if preset.world(target.world().seed).profile == target.world().profile
                        && preset.world(target.world().seed).sea_level
                            == target.world().sea_level =>
                {
                    Color::srgb(0.065, 0.37, 0.33)
                }
                _ => Color::srgb(0.095, 0.15, 0.21),
            };
        }
        for (setting, mut text) in &mut values {
            let next = setting.value(target.world(), &lod);
            if text.0 != next {
                text.0 = next;
            }
        }
    }
    panel.display = if target.showing() {
        Display::Flex
    } else {
        Display::None
    };
}

#[cfg(test)]
mod atmosphere_tests {
    use super::*;

    #[test]
    fn height_steps_are_reversible_at_twenty_kilometers() {
        let mut world = World::default();
        let mut lod = LodSettings::default();
        world.profile.atmosphere_height = AtmosphereHeight::Explicit { height_m: 20_000. };
        for step in [1, -1] {
            Choice::Adjust(Setting::AirHeight, step).change(&mut world, &mut lod, 0.);
        }
        assert_eq!(world.atmosphere().height_m, 20_000.);
    }

    #[test]
    fn editing_height_overrides_auto_and_mode_restores_it() {
        let mut world = World::default();
        let mut lod = LodSettings::default();
        let height = world.atmosphere().height_m;
        Choice::Adjust(Setting::AirHeight, 1).change(&mut world, &mut lod, 0.);
        assert!(world.atmosphere().height_m > height);
        assert_eq!(Setting::AirMode.value(world, &lod), "Explicit");
        Choice::Adjust(Setting::AirMode, -1).change(&mut world, &mut lod, 0.);
        assert_eq!(world.atmosphere().height_m, height);
        assert_eq!(Setting::AirMode.value(world, &lod), "Automatic");
    }
}
