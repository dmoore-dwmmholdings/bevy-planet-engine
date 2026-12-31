//! Game-side policy demonstration. Only the marked slot is interactive.
use super::*;

#[derive(Component)]
pub struct Marker;
#[derive(Resource)]
pub struct Demo {
    target: Candidate,
    fallback: Vec3,
    enabled: bool,
    clearing: bool,
    saved: Vec<u8>,
    status: &'static str,
}

pub fn setup(
    commands: &mut Commands,
    patch: &Patch,
    sampler: &SurfaceSampler,
    focus: Dir3,
    enabled: bool,
) {
    if patch.scales {
        return;
    }
    let Some(target) = patch
        .population
        .nearby(focus, 0.028)
        .filter(|c| c.id.layer == TREE)
        .min_by(|a, b| {
            a.direction
                .distance_squared(*focus)
                .total_cmp(&b.direction.distance_squared(*focus))
        })
    else {
        return;
    };
    commands.insert_resource(Demo {
        fallback: sampler.site(target.direction).local_position(1., 0.),
        target,
        enabled,
        clearing: false,
        saved: patch.population.save_changes(),
        status: "Ready",
    });
    commands.spawn((
        Marker,
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            width: px(150),
            height: px(36),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(Color::srgb(0.08, 0.19, 0.17)),
        children![(
            Text::new("Destroy tree [H]"),
            TextFont::from_font_size(15.),
            TextColor(Color::WHITE)
        )],
    ));
}

pub fn actions(
    keys: Res<ButtonInput<KeyCode>>,
    mut patch: ResMut<Patch>,
    mut demo: ResMut<Demo>,
    mut button: Single<(&Node, &Visibility, &mut BackgroundColor), With<Marker>>,
    mouse: Res<ButtonInput<MouseButton>>,
    window: Single<&Window, With<PrimaryWindow>>,
) {
    if keys.just_pressed(KeyCode::KeyI) {
        demo.enabled = !demo.enabled;
    }
    if !demo.enabled {
        return;
    }
    let hover = if let (Val::Px(x), Val::Px(y), Some(cursor)) =
        (button.0.left, button.0.top, window.cursor_position())
    {
        *button.1 == Visibility::Visible && Rect::new(x, y, x + 150., y + 36.).contains(cursor)
    } else {
        false
    };
    let clicked = hover && mouse.just_pressed(MouseButton::Left);
    button.2.0 = if hover {
        Color::srgb(0.13, 0.35, 0.28)
    } else {
        Color::srgb(0.055, 0.18, 0.16)
    };
    let pop = &mut patch.population;
    if (clicked || keys.just_pressed(KeyCode::KeyH)) && pop.remove(demo.target.id) {
        demo.status = "Destroyed";
    }
    if keys.just_pressed(KeyCode::KeyB) {
        demo.clearing = !demo.clearing;
        if demo.clearing {
            pop.exclude_layer(1, TREE, demo.target.direction, 0.007);
        } else {
            pop.include(1);
        }
    }
    if keys.just_pressed(KeyCode::KeyS) {
        demo.saved = pop.save_changes();
        demo.status = "Saved in memory";
    }
    if keys.just_pressed(KeyCode::KeyR) {
        pop.load_changes(&demo.saved).unwrap();
        demo.status = "Loaded";
    }
    if keys.just_pressed(KeyCode::KeyU) {
        pop.restore_slot(demo.target.id);
        demo.status = "Restored";
    }
}

pub fn locate(
    patch: Res<Patch>,
    demo: Res<Demo>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>,
    terrain: Single<(&GlobalTransform, &TerrainLod)>,
    mut marker: Single<(&mut Node, &mut Visibility), With<Marker>>,
) {
    *marker.1 = Visibility::Hidden;
    if !demo.enabled || patch.population.get(demo.target.id).is_none() {
        return;
    }
    let (lens, pose) = *camera;
    let (model, lod) = *terrain;
    let eye = model
        .affine()
        .inverse()
        .transform_point3(pose.translation());
    let position = lod
        .ground()
        .and_then(|g| g.terrain_point(demo.target.direction, eye))
        .unwrap_or(demo.fallback);
    if (eye - position).dot(position) <= 0. {
        return;
    }
    if let Ok(point) = lens.world_to_viewport(pose, model.transform_point(position)) {
        marker.0.left = px(point.x - 75.);
        marker.0.top = px(point.y + 8.);
        *marker.1 = Visibility::Visible;
    }
}

pub fn label(demo: Option<Res<Demo>>) -> String {
    if let Some(d) = demo
        && d.enabled
    {
        return format!(
            "\n{}    B  Clearance {}    S  Save    R  Load    U  Restore",
            d.status,
            if d.clearing { "on" } else { "off" }
        );
    }
    String::new()
}

// Reuse screen-space symbols across mesh swaps and detail transitions.
#[derive(Component)]
pub struct Symbol;

pub fn fallbacks(
    mut commands: Commands,
    stats: Res<ViewStats>,
    mut pool: Query<(&mut Node, &mut Visibility, &mut Text), With<Symbol>>,
) {
    let mut nodes = pool.iter_mut();
    for &(p, layer) in &stats.fallbacks {
        let (w, h) = if stats.compact { (4., 4.) } else { (10., 16.) };
        let node = Node {
            width: px(w),
            height: px(h),
            position_type: PositionType::Absolute,
            left: px(p.x - w / 2.),
            top: px(p.y - h / 2.),
            ..default()
        };
        let glyph = if stats.compact {
            ""
        } else if layer == TREE {
            "T"
        } else {
            "R"
        };
        if let Some((mut layout, mut visibility, mut text)) = nodes.next() {
            *layout = node;
            *visibility = Visibility::Visible;
            if text.0 != glyph {
                text.0 = glyph.into();
            }
        } else {
            commands.spawn((
                Symbol,
                node,
                Visibility::Visible,
                Text::new(glyph),
                TextFont::from_font_size(13.),
                TextColor(Color::WHITE),
                BackgroundColor(Color::srgba(0.03, 0.09, 0.07, 0.85)),
                ZIndex(-1),
            ));
        }
    }
    for (_, mut visibility, _) in nodes {
        *visibility = Visibility::Hidden;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_reuse_and_hide_without_leaving_phantom_blockers() {
        let mut app = App::new();
        fn assert_current(
            stats: Res<ViewStats>,
            symbols: Query<(&Visibility, &Node), With<Symbol>>,
        ) {
            let visible: Vec<_> = symbols
                .iter()
                .filter(|(v, _)| **v == Visibility::Visible)
                .collect();
            assert_eq!(visible.len(), stats.fallbacks.len());
            for (_, node) in visible {
                assert_eq!(node.left, px(stats.fallbacks[0].0.x - 5.));
            }
        }
        app.init_resource::<ViewStats>().add_systems(
            PostUpdate,
            (
                assert_current.in_set(bevy::ui::UiSystems::Prepare),
                assert_current
                    .in_set(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
            ),
        );
        schedule_markers(&mut app);
        for layers in [vec![TREE, BOULDER], vec![BOULDER], vec![]] {
            app.world_mut().resource_mut::<ViewStats>().fallbacks = layers
                .iter()
                .map(|&l| (Vec2::splat(layers.len() as f32), l))
                .collect();
            app.update();
            let w = app.world_mut();
            let mut q = w.query_filtered::<(&Visibility, &Text), With<Symbol>>();
            assert_eq!(q.iter(w).count(), 2);
            let visible: Vec<_> = q
                .iter(w)
                .filter(|(v, _)| **v == Visibility::Visible)
                .map(|(_, t)| t.0.as_str())
                .collect();
            assert_eq!(visible.len(), layers.len());
            for l in layers {
                assert!(visible.contains(&if l == TREE { "T" } else { "R" }));
            }
        }
    }

    #[test]
    fn interaction_survives_hidden_models_and_distinguishes_clearance_from_destruction() {
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Surface>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_systems(Startup, super::super::setup)
            .add_systems(Update, actions);
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app.update();
        app.world_mut().resource_mut::<Patch>().visible = false;
        let id = app.world().resource::<Demo>().target.id;
        let mut press = |key, active| {
            let mut keys = ButtonInput::default();
            keys.press(key);
            app.insert_resource(keys);
            app.update();
            assert_eq!(
                app.world().resource::<Patch>().population.get(id).is_some(),
                active,
                "{key:?}"
            );
        };
        use KeyCode::*;
        press(KeyI, true);
        press(KeyB, false);
        press(KeyH, false);
        press(KeyB, true);
        press(KeyH, false);
        press(KeyS, false);
        press(KeyU, true);
        press(KeyR, false);
    }
}
