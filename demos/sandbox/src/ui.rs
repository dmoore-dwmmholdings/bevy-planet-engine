use super::*;
use bevy::ui::UiGlobalTransform;

pub const PANEL_WIDTH: f32 = 318.0;
pub const MINT: Color = Color::srgb(0.43, 0.91, 0.79);
const MUTED: Color = Color::srgb(0.61, 0.70, 0.79);
const INK: Color = Color::srgb(0.035, 0.062, 0.092);

#[derive(Component, Clone, Copy)]
pub enum Readout {
    Seed,
    Type,
    Sea,
    Size,
    Distance,
    Angle,
    Inspect,
    Status,
    Rate,
    Note,
    Pause,
    Sun,
}

fn label(commands: &mut Commands, parent: Entity, title: &str, size: f32, color: Color) -> Entity {
    commands
        .spawn((
            ChildOf(parent),
            Text::new(title),
            TextColor(color),
            TextFont::from_font_size(size),
        ))
        .id()
}
fn row(commands: &mut Commands, parent: Entity) -> Entity {
    commands
        .spawn((
            ChildOf(parent),
            Node {
                width: percent(100),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                column_gap: px(7),
                ..default()
            },
        ))
        .id()
}
fn button(
    commands: &mut Commands,
    parent: Entity,
    title: &str,
    action: Action,
    wide: bool,
) -> Entity {
    let button = commands
        .spawn((
            ChildOf(parent),
            action,
            Node {
                width: if wide { percent(100) } else { px(32) },
                height: if wide { px(38) } else { px(30) },
                border_radius: BorderRadius::all(px(6)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(INK),
        ))
        .id();
    label(
        commands,
        button,
        title,
        15.0,
        if action == Action::Launch {
            INK
        } else {
            Color::WHITE
        },
    )
}
fn stepper(commands: &mut Commands, panel: Entity, key: Readout, action: fn(i32) -> Action) {
    let line = row(commands, panel);
    button(commands, line, "-", action(-1), false);
    let id = label(commands, line, "", 15.0, Color::WHITE);
    commands.entity(id).insert(key);
    button(commands, line, "+", action(1), false);
}

pub fn panel(mut commands: Commands) {
    let panel = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: px(PANEL_WIDTH),
                height: percent(100),
                padding: UiRect::axes(px(23), px(24)),
                row_gap: px(6),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            BackgroundColor(Color::srgba(0.025, 0.045, 0.075, 0.96)),
        ))
        .id();
    label(&mut commands, panel, "ORBIT WORKSHOP", 13.0, MINT);
    label(&mut commands, panel, "Create a world", 28.0, Color::WHITE);
    let mode = button(&mut commands, panel, "", Action::Terrain, true);
    commands.entity(mode).insert(Readout::Type);
    button(
        &mut commands,
        panel,
        "Planet generator     G",
        Action::Editor,
        true,
    );
    stepper(&mut commands, panel, Readout::Seed, Action::Seed);
    stepper(&mut commands, panel, Readout::Sea, Action::Sea);
    stepper(&mut commands, panel, Readout::Size, Action::Size);
    let preview = button(&mut commands, panel, "", Action::Inspect, true);
    commands.entity(preview).insert(Readout::Inspect);
    label(&mut commands, panel, "ORBIT", 13.0, MINT);
    stepper(&mut commands, panel, Readout::Distance, Action::Distance);
    stepper(&mut commands, panel, Readout::Angle, Action::Angle);
    button(
        &mut commands,
        panel,
        "Place in orbit     Enter",
        Action::Launch,
        true,
    );
    let note = label(&mut commands, panel, "", 14.0, MUTED);
    commands.entity(note).insert(Readout::Note);
    label(&mut commands, panel, "SIMULATION", 13.0, MINT);
    let status = label(&mut commands, panel, "", 15.0, Color::WHITE);
    commands.entity(status).insert(Readout::Status);
    let star = button(&mut commands, panel, "", Action::Sun, true);
    commands.entity(star).insert(Readout::Sun);
    stepper(&mut commands, panel, Readout::Rate, Action::Rate);
    let pause = button(&mut commands, panel, "", Action::Pause, true);
    commands.entity(pause).insert(Readout::Pause);
    button(&mut commands, panel, "Remove last body", Action::Undo, true);
    label(
        &mut commands,
        panel,
        "Drag to set an orbit or rotate in Inspect. Scroll to zoom. Red marks occupied orbits.",
        14.0,
        MUTED,
    );
}

pub fn input(
    window: Single<&Window>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut actions: ResMut<Actions>,
    mut buttons: Query<(
        &Action,
        &ComputedNode,
        &UiGlobalTransform,
        &mut BackgroundColor,
    )>,
) {
    let cursor = window.physical_cursor_position();
    for (action, node, transform, mut bg) in &mut buttons {
        let hovered = cursor.is_some_and(|p| node.contains_point(*transform, p));
        if hovered && mouse.just_pressed(MouseButton::Left) {
            actions.0.push(*action);
        }
        bg.0 = match (action, hovered) {
            (Action::Launch, true) => Color::WHITE,
            (Action::Launch, false) => MINT,
            (_, true) => Color::srgb(0.21, 0.31, 0.41),
            _ => Color::srgb(0.095, 0.15, 0.21),
        };
    }
    use KeyCode::*;
    for (key, action) in [
        (KeyN, Action::Seed(1)),
        (KeyS, Action::Sun),
        (KeyP, Action::Seed(-1)),
        (KeyM, Action::Terrain),
        (BracketLeft, Action::Sea(-1)),
        (BracketRight, Action::Sea(1)),
        (ArrowUp, Action::Distance(1)),
        (ArrowDown, Action::Distance(-1)),
        (ArrowLeft, Action::Angle(-1)),
        (ArrowRight, Action::Angle(1)),
        (Tab, Action::Inspect),
        (Enter, Action::Launch),
        (Backspace, Action::Undo),
        (Comma, Action::Rate(-1)),
        (Period, Action::Rate(1)),
    ] {
        if keys.just_pressed(key) {
            actions.0.push(action);
        }
    }
}

pub fn labels(w: Res<Workshop>, play: Res<Playback>, mut labels: Query<(&Readout, &mut Text)>) {
    for (key, mut text) in &mut labels {
        let s = match key {
            Readout::Seed => format!("Seed   {:04}", w.world.seed),
            Readout::Sun => format!("Sun  {:.0} K   /   Change", TEMPERATURES[w.star_index]),
            Readout::Type => if w.rocky {
                "Cratered moon   /   Switch"
            } else {
                "Planet   /   Switch"
            }
            .into(),
            Readout::Sea => {
                if w.rocky {
                    format!("Impacts   {}", w.world.impacts)
                } else {
                    format!("Sea level   {:+.1}%", 100.0 * w.world.sea_level)
                }
            }
            Readout::Size => format!("Radius   {:.2}", w.radius),
            Readout::Distance => format!("Distance   {:.2}", w.orbit),
            Readout::Angle => format!("Angle   {:.0} deg", w.angle.to_degrees().rem_euclid(360.0)),
            Readout::Inspect => if w.inspect {
                "Show system     Tab"
            } else {
                "Inspect world     Tab"
            }
            .into(),
            Readout::Rate => format!("Speed   {}x", w.speed),
            Readout::Status => format!(
                "1 sun  /  {} bodies  /  {}",
                w.placed.len(),
                if play.paused { "Paused" } else { "Live" }
            ),
            Readout::Pause => if play.paused {
                "Resume     Space"
            } else {
                "Pause     Space"
            }
            .into(),
            Readout::Note => {
                if w.note.is_empty() {
                    "Preview only until placed.".into()
                } else {
                    w.note.clone()
                }
            }
        };
        if text.0 != s {
            text.0 = s;
        }
    }
}
