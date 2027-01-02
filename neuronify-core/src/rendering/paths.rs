use std::collections::{BTreeMap, HashMap, HashSet};

use glam::Vec3;
use hecs::{Entity, EntityRef};

use crate::components::*;
use crate::constants::*;
use crate::measurement::is_meter;
use crate::rendering::colors::*;
use crate::rendering::connections::picture_wire_points;
use crate::rendering::cylinders::axon_radius;
use crate::rendering::shapes::{shown_voltage, voltage_fraction};
use crate::stimuli::{current_at, edge_toward, framed_size, GeneratorDynamics};
use crate::tips::{Tip, TipKind};

/// Spacing between the joints along a connection, the same as between compartments.
const JOINT_SPACING: f32 = 2.0 * NODE_RADIUS;
const MAX_SEGMENTS: usize = 12;
/// Largest sideways bend of a connection, as a fraction of its length.
const MAX_BEND: f32 = 0.1;
/// Radius of a connection with strength 1, the same as the thinnest axon.
const CONNECTION_RADIUS: f32 = 0.16;
/// Distance from the synapse marker to the centre of the target.
const SYNAPSE_GAP: f32 = 2.0 * NODE_RADIUS;
const SOMA_TERMINAL_RADIUS: f32 = 0.5 * NODE_RADIUS;
const COMPARTMENT_TERMINAL_RADIUS: f32 = 0.3 * NODE_RADIUS;
const CLEFT: f32 = SYNAPSE_GAP - NODE_RADIUS - SOMA_TERMINAL_RADIUS;
const MIN_TERMINAL_SCALE: f32 = 0.4;
const BAR_SCALE: f32 = 1.2;

/// The tube a connection is drawn as, from the source towards the target.
///
/// Directional connections stop short of the target, where the synapse marker goes.
pub struct ConnectionPath {
    pub points: Vec<Vec3>,
    pub radius: f32,
    pub start_color: Vec3,
    pub end_color: Vec3,
    pub terminal: Option<Terminal>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Terminal {
    pub shape: TerminalShape,
    pub radius: f32,
    pub direction: Vec3,
    pub color: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalShape {
    Knob,
    Bar,
}

impl TerminalShape {
    fn of(source: EntityRef) -> TerminalShape {
        match source
            .get::<&NeuronType>()
            .is_some_and(|neuron_type| *neuron_type == NeuronType::Inhibitory)
        {
            true => TerminalShape::Bar,
            false => TerminalShape::Knob,
        }
    }
}

impl Terminal {
    pub fn reach(&self) -> f32 {
        match self.shape {
            TerminalShape::Knob => self.radius,
            TerminalShape::Bar => BAR_SCALE * self.radius,
        }
    }
}

impl ConnectionPath {
    pub fn length(&self) -> f32 {
        self.points.windows(2).map(|w| w[0].distance(w[1])).sum()
    }

    /// The point a fraction `t` of the way along the path.
    pub fn point_at(&self, t: f32) -> Vec3 {
        let mut remaining = t.clamp(0.0, 1.0) * self.length();
        for w in self.points.windows(2) {
            let length = w[0].distance(w[1]);
            if remaining <= length && length > 0.0 {
                return w[0].lerp(w[1], remaining / length);
            }
            remaining -= length;
        }
        *self.points.last().unwrap_or(&Vec3::ZERO)
    }

    /// Distance from `point` to the nearest segment it lies alongside, if any.
    pub fn distance_to(&self, point: Vec3) -> Option<f32> {
        self.points
            .windows(2)
            .filter_map(|w| distance_to_segment(w[0], w[1], point))
            .reduce(f32::min)
    }
}

pub fn distance_to_segment(start: Vec3, end: Vec3, point: Vec3) -> Option<f32> {
    let along = end - start;
    let t = (point - start).dot(along) / along.length_squared();
    (0.0..=1.0)
        .contains(&t)
        .then(|| point.distance(start + t * along))
}

struct Coloring<'a> {
    display: NeuronDisplay,
    palette: &'a Palette,
    time: Milliseconds,
}

fn connection_colors(
    world: &hecs::World,
    from: EntityRef,
    to: EntityRef,
    coloring: &Coloring,
) -> (Vec3, Vec3) {
    let Coloring {
        display,
        palette,
        time,
    } = coloring;
    let value = |target: EntityRef| -> f32 {
        if let (true, Some(state)) = (target.has::<Compartment>(), target.get::<&NodeState>()) {
            shown_fraction(shown_voltage(&state, display))
        } else if let Some(state) = target.get::<&NodeState>() {
            let neuron = target.get::<&LeakyNeuron>();
            if let Some(neuron) = neuron {
                voltage_fraction(&neuron, &state, display)
            } else {
                0.5
            }
        } else {
            1.0
        }
    };
    let start_value = value(from);
    let end_value = value(to);
    if let Some(current) = current_at(world, from.entity(), *time) {
        let color = current_color(current);
        (color, color)
    } else if from.has::<GeneratorDynamics>() {
        let color = palette.generator(
            from.get::<&NeuronType>()
                .map_or_else(Default::default, |t| *t),
        );
        (color, color)
    } else if let Some(neuron_type) = from.get::<&NeuronType>() {
        (
            palette.neurocolor(&neuron_type, start_value),
            palette.neurocolor(&neuron_type, end_value),
        )
    } else {
        (palette.neutral, palette.neutral)
    }
}

fn framed_edge(world: &hecs::World, entity: Entity, center: Vec3, toward: Vec3) -> Vec3 {
    framed_size(world, entity)
        .and_then(|size| edge_toward(center, toward, size))
        .unwrap_or(center)
}

fn quadratic_bezier(p0: Vec3, p1: Vec3, p2: Vec3, t: f32) -> Vec3 {
    let u = 1.0 - t;
    u * u * p0 + 2.0 * u * t * p1 + t * t * p2
}

/// Samples a bent line from `start` to `end`, cut `trim` short of `end`.
fn bent_line(start: Vec3, end: Vec3, bend: f32, trim: f32) -> Vec<Vec3> {
    let diff = end - start;
    let length = diff.length();
    let side = diff.cross(Vec3::Y).normalize_or_zero();
    let control = (start + end) * 0.5 + side * bend * length;
    let steps = ((length / JOINT_SPACING).ceil() as usize).clamp(1, MAX_SEGMENTS);
    let mut points: Vec<Vec3> = (0..=steps)
        .map(|i| quadratic_bezier(start, control, end, i as f32 / steps as f32))
        .collect();
    let mut keep = points.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>() - trim;
    for i in 1..points.len() {
        let segment = points[i - 1].distance(points[i]);
        if keep <= segment {
            if keep > 0.0 {
                points[i] = points[i - 1].lerp(points[i], keep / segment);
                points.truncate(i + 1);
            } else {
                points.truncate(i);
            }
            break;
        }
        keep -= segment;
    }
    points
}

/// How thick a synapse that has learned nothing is drawn, as a fraction of a fully learned one.
const LEAST_LEARNED: f32 = 0.15;
/// How much of its color a synapse that has learned nothing keeps. The rest is the floor's.
const LEAST_COLOR: f32 = 0.3;
const UNLEARNED_TERMINAL_SCALE: f32 = 0.5;
const LEARNED_TERMINAL_SCALE: f32 = 1.7;
/// The recent change, as a fraction of the ceiling, that gives a synapse the full color of a change.
const CLEAR_CHANGE: f32 = 0.05;

/// How a learning synapse shows its strength, and whether it just gained or lost some.
struct Learned {
    strength: f32,
    change: f32,
}

impl Learned {
    fn of(world: &hecs::World, synapse: Entity) -> Option<Learned> {
        let strength = world.get::<&Plasticity>(synapse).ok()?.relative();
        let before = world
            .get::<&LearningTrail>(synapse)
            .map_or(strength, |trail| trail.relative);
        Some(Learned {
            strength: strength as f32,
            change: (strength - before) as f32,
        })
    }

    fn terminal_scale(&self) -> f32 {
        UNLEARNED_TERMINAL_SCALE
            + (LEARNED_TERMINAL_SCALE - UNLEARNED_TERMINAL_SCALE) * self.strength
    }

    fn color(&self, color: Vec3, palette: &Palette) -> Vec3 {
        let kept = LEAST_COLOR + (1.0 - LEAST_COLOR) * self.strength;
        let changed = match self.change > 0.0 {
            true => strengthened_color(),
            false => weakened_color(),
        };
        palette
            .floor
            .lerp(color, kept)
            .lerp(changed, (self.change.abs() / CLEAR_CHANGE).min(1.0))
    }
}

/// Paths for the connections drawn as tubes, keyed by connection entity.
pub fn connection_paths(
    world: &hecs::World,
    radii: &HashMap<Entity, f32>,
    palette: &Palette,
    time: Milliseconds,
) -> BTreeMap<Entity, ConnectionPath> {
    let coloring = Coloring {
        display: NeuronDisplay::of(world),
        palette,
        time,
    };
    let mut wires = picture_wire_points(world);
    let pairs: HashSet<(Entity, Entity)> = world
        .query::<&Connection>()
        .iter()
        .map(|c| (c.from, c.to))
        .collect();
    world
        .query::<(Entity, (&Connection, Option<&Cable>))>()
        .iter()
        .filter(|(_, (connection, _))| !is_meter(world, connection.to))
        .filter(|(_, (connection, cable))| connection.directional || cable.is_none())
        .filter_map(|(entity, (connection, _))| {
            if let Some(points) = wires.remove(&entity) {
                return Some((entity, wire_path(points, palette)));
            }
            // Reciprocal pairs bend to opposite sides so both stay visible.
            // An axon terminal continues its chain of compartments straight.
            let bend = if pairs.contains(&(connection.to, connection.from)) {
                BEZIER_BEND_FRACTION
            } else if world.satisfies::<&Compartment>(connection.from) {
                0.0
            } else {
                ((entity.id() as f32 * 0.618_034).fract() * 2.0 - 1.0) * MAX_BEND
            };
            let target = world.get::<&Position>(connection.to).ok()?.position;
            let end = glided_end(world, entity, target);
            let learned = Learned::of(world, entity);
            Some((
                entity,
                learning_path(world, connection, learned, end, bend, radii, &coloring)?,
            ))
        })
        .collect()
}

fn wire_path(points: Vec<Vec3>, palette: &Palette) -> ConnectionPath {
    ConnectionPath {
        points,
        radius: CONNECTION_RADIUS,
        start_color: palette.neutral,
        end_color: palette.neutral,
        terminal: None,
    }
}

pub fn ending_path(
    world: &hecs::World,
    from: Entity,
    to: Entity,
    palette: &Palette,
    time: Milliseconds,
) -> Option<ConnectionPath> {
    let connection = Connection {
        from,
        to,
        strength: 1.0,
        directional: true,
    };
    let radii = crate::rendering::compartment_radii(world);
    let coloring = Coloring {
        display: NeuronDisplay::of(world),
        palette,
        time,
    };
    path_ending_at(world, &connection, None, 0.0, &radii, &coloring)
}

pub fn ending_path_to(
    world: &hecs::World,
    from: Entity,
    onto: Entity,
    end: Vec3,
    radius: f32,
    palette: &Palette,
    time: Milliseconds,
) -> Option<ConnectionPath> {
    let connection = Connection {
        from,
        to: onto,
        strength: 1.0,
        directional: true,
    };
    let mut radii = crate::rendering::compartment_radii(world);
    radii.insert(onto, radius);
    let coloring = Coloring {
        display: NeuronDisplay::of(world),
        palette,
        time,
    };
    path_ending_at(world, &connection, Some(end), 0.0, &radii, &coloring)
}

fn glided_end(world: &hecs::World, connection: Entity, end: Vec3) -> Option<Vec3> {
    let gliding = *world.get::<&Gliding>(connection).ok()?;
    let progress = (crate::input::now() - gliding.since) / crate::editor::GLIDE_DURATION;
    let left = 1.0 - progress.clamp(0.0, 1.0) as f32;
    Some(gliding.from.lerp(end, 1.0 - left * left * left))
}

pub fn tip_path(
    world: &hecs::World,
    tip: &Tip,
    palette: &Palette,
    time: Milliseconds,
) -> Option<ConnectionPath> {
    let path = dangling_path(world, tip.from, &[tip.root, tip.knob], palette, time)?;
    let radius = match tip.kind {
        TipKind::Synapse => path.radius,
        TipKind::Axon => axon_radius(&NeuronDisplay::of(world), Preparation::of(world)),
    };
    Some(ConnectionPath { radius, ..path })
}

pub fn dangling_path(
    world: &hecs::World,
    from: Entity,
    points: &[Vec3],
    palette: &Palette,
    time: Milliseconds,
) -> Option<ConnectionPath> {
    let [.., before, end] = points else {
        return None;
    };
    let source = world.entity(from).ok()?;
    let coloring = Coloring {
        display: NeuronDisplay::of(world),
        palette,
        time,
    };
    let (start_color, end_color) = connection_colors(world, source, source, &coloring);
    Some(ConnectionPath {
        points: points.to_vec(),
        radius: CONNECTION_RADIUS,
        start_color,
        end_color,
        terminal: Some(Terminal {
            shape: TerminalShape::of(source),
            radius: SOMA_TERMINAL_RADIUS,
            direction: (*end - *before).normalize_or_zero(),
            color: terminal_color(),
        }),
    })
}

pub fn full_terminal_radius(radii: &HashMap<Entity, f32>, target: Entity) -> f32 {
    match radii.contains_key(&target) {
        true => COMPARTMENT_TERMINAL_RADIUS,
        false => SOMA_TERMINAL_RADIUS,
    }
}

fn path_ending_at(
    world: &hecs::World,
    connection: &Connection,
    end: Option<Vec3>,
    bend: f32,
    radii: &HashMap<Entity, f32>,
    coloring: &Coloring,
) -> Option<ConnectionPath> {
    learning_path(world, connection, None, end, bend, radii, coloring)
}

fn learning_path(
    world: &hecs::World,
    connection: &Connection,
    learned: Option<Learned>,
    end: Option<Vec3>,
    bend: f32,
    radii: &HashMap<Entity, f32>,
    coloring: &Coloring,
) -> Option<ConnectionPath> {
    let from = world.entity(connection.from).ok()?;
    let to = world.entity(connection.to).ok()?;
    let start = from.get::<&Position>()?.position;
    let end = match end {
        Some(end) => end,
        None => to.get::<&Position>()?.position,
    };
    let start = framed_edge(world, connection.from, start, end);
    let end = framed_edge(world, connection.to, end, start);
    let from_compartment = from.has::<Compartment>();
    let target_radius = radii.get(&connection.to).copied();
    let terminal_radius = full_terminal_radius(radii, connection.to);
    let terminal_radius = if from_compartment {
        terminal_radius * (connection.strength as f32).sqrt().max(MIN_TERMINAL_SCALE)
    } else {
        terminal_radius * learned.as_ref().map_or(1.0, Learned::terminal_scale)
    };
    let trim = match (connection.directional, target_radius) {
        (false, _) => 0.0,
        (true, Some(radius)) => radius + terminal_radius + CLEFT,
        (true, None) => NODE_RADIUS + terminal_radius + CLEFT,
    };
    let radius = match radii.get(&connection.from) {
        Some(&radius) if from_compartment => radius,
        _ => {
            let learned = learned
                .as_ref()
                .map_or(1.0, |learned| learned.strength.max(LEAST_LEARNED));
            (CONNECTION_RADIUS * connection.strength as f32 * learned).max(0.05)
        }
    };
    let (start_color, end_color) = connection_colors(world, from, to, coloring);
    let shown = |color: Vec3| match &learned {
        Some(learned) => learned.color(color, coloring.palette),
        None => color,
    };
    let points = bent_line(start, end, bend, trim);
    let terminal_direction = match &points[..] {
        [.., before, last] => *last - *before,
        _ => end - start,
    }
    .normalize_or_zero();
    Some(ConnectionPath {
        points,
        radius,
        start_color: shown(start_color),
        end_color: shown(end_color),
        terminal: connection.directional.then_some(Terminal {
            shape: TerminalShape::of(from),
            radius: terminal_radius,
            direction: terminal_direction,
            color: shown(terminal_color()),
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(bend: f32, trim: f32) -> ConnectionPath {
        ConnectionPath {
            points: bent_line(Vec3::ZERO, Vec3::new(20.0, 0.0, 0.0), bend, trim),
            radius: CONNECTION_RADIUS,
            start_color: Vec3::ONE,
            end_color: Vec3::ONE,
            terminal: (trim > 0.0).then_some(Terminal {
                shape: TerminalShape::Knob,
                radius: SOMA_TERMINAL_RADIUS,
                direction: Vec3::X,
                color: terminal_color(),
            }),
        }
    }

    #[test]
    fn each_end_of_a_connection_shows_the_voltage_of_its_own_neuron() {
        use crate::elements::{spawn_synapse, Element};
        let mut world = hecs::World::new();
        let from = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
        let to = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::new(10.0, 0.0, 0.0));
        let connection = spawn_synapse(&mut world, from, to);
        *world.get::<&mut NodeState>(from).unwrap() = NodeState::at(Millivolts(-50.0));
        *world.get::<&mut NodeState>(to).unwrap() = NodeState::at(Millivolts(-80.0));

        let paths = connection_paths(
            &world,
            &HashMap::new(),
            &Theme::Dark.palette(),
            Milliseconds::ZERO,
        );

        let path = &paths[&connection];
        let brightness = |color: Vec3| color.x + color.y + color.z;
        assert!(brightness(path.start_color) > brightness(path.end_color));
    }

    fn learning_path_at(weight: f64, before: f64) -> ConnectionPath {
        use crate::elements::{spawn_synapse, Element};
        let mut world = hecs::World::new();
        let from = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
        let to = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::new(10.0, 0.0, 0.0));
        let synapse = spawn_synapse(&mut world, from, to);
        let trail = LearningTrail { relative: before };
        world
            .insert(synapse, (Plasticity::starting_at(weight), trail))
            .unwrap();
        let palette = Theme::Dark.palette();
        connection_paths(&world, &HashMap::new(), &palette, Milliseconds::ZERO)
            .remove(&synapse)
            .unwrap()
    }

    #[test]
    fn the_end_of_a_synapse_grows_as_it_learns_without_touching_the_target() {
        let weak = learning_path_at(0.0, 0.0);
        let strong = learning_path_at(1.0, 1.0);
        let radius = |path: &ConnectionPath| path.terminal.unwrap().radius;
        assert!(radius(&strong) > 3.0 * radius(&weak));
        for path in [weak, strong] {
            let end = *path.points.last().unwrap();
            let gap = end.distance(Vec3::new(10.0, 0.0, 0.0)) - NODE_RADIUS - radius(&path);
            assert!((gap - CLEFT).abs() < 0.1, "{gap}");
        }
    }

    #[test]
    fn a_synapse_takes_the_color_of_its_change_and_loses_it_once_the_trail_catches_up() {
        for (before, changed) in [(0.4, strengthened_color()), (0.6, weakened_color())] {
            let path = learning_path_at(0.5, before);
            for color in [
                path.start_color,
                path.end_color,
                path.terminal.unwrap().color,
            ] {
                assert!(color.distance(changed) < 1e-5);
            }
        }
        let settled = learning_path_at(1.0, 1.0);
        assert!(settled.terminal.unwrap().color.distance(terminal_color()) < 1e-5);
    }

    #[test]
    fn a_synapse_gets_thicker_as_it_learns() {
        use crate::elements::{spawn_synapse, Element};
        let mut world = hecs::World::new();
        let from = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
        let to = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::new(10.0, 0.0, 0.0));
        let synapse = spawn_synapse(&mut world, from, to);
        let mut radius = |weight| {
            world
                .insert_one(synapse, Plasticity::starting_at(weight))
                .unwrap();
            let palette = Theme::Dark.palette();
            connection_paths(&world, &HashMap::new(), &palette, Milliseconds::ZERO)[&synapse].radius
        };
        assert!(radius(0.0) > 0.0);
        assert!(radius(0.5) > radius(0.2));
        assert_eq!(radius(1.0), CONNECTION_RADIUS);
    }

    #[test]
    fn stops_short_of_the_target() {
        let path = path(MAX_BEND, SYNAPSE_GAP);
        let end = *path.points.last().unwrap();
        assert!((end.distance(Vec3::new(20.0, 0.0, 0.0)) - SYNAPSE_GAP).abs() < 0.1);
        assert!(path
            .points
            .windows(2)
            .all(|w| w[0].distance(w[1]) <= JOINT_SPACING * 1.1));
    }

    #[test]
    fn spikes_and_erasing_follow_the_bend() {
        let path = path(MAX_BEND, SYNAPSE_GAP);
        assert_eq!(path.point_at(0.0), Vec3::ZERO);
        assert_eq!(path.point_at(1.0), *path.points.last().unwrap());
        let middle = path.point_at(0.5);
        assert!(
            middle.z.abs() > 0.5,
            "the middle should be bent, got {middle}"
        );
        assert!(path.distance_to(middle).unwrap() < 1e-4);
        assert!(path.distance_to(Vec3::new(10.0, 0.0, 0.0)).unwrap() > 0.5);
    }

    #[test]
    fn long_connections_have_a_limited_number_of_joints() {
        let target = Vec3::new(500.0, 0.0, 0.0);
        let points = bent_line(Vec3::ZERO, target, MAX_BEND, SYNAPSE_GAP);
        assert_eq!(points.len(), MAX_SEGMENTS + 1);
        let end = *points.last().unwrap();
        assert!((end.distance(target) - SYNAPSE_GAP).abs() < 0.1);
    }

    #[test]
    fn an_axon_ending_leaves_the_same_cleft_on_a_compartment_as_on_a_soma() {
        let mut world = hecs::World::new();
        let compartment_at = |world: &mut hecs::World, x: f32| {
            world.spawn((
                Position {
                    position: Vec3::new(x, 0.0, 0.0),
                },
                Compartment,
                NeuronType::Excitatory,
            ))
        };
        let tip = compartment_at(&mut world, 0.0);
        let dendrite = compartment_at(&mut world, 5.0);
        let soma =
            crate::elements::Element::ExcitatoryNeuron.spawn(&mut world, Vec3::new(-5.0, 0.0, 0.0));
        let onto_dendrite = crate::elements::spawn_ending(&mut world, tip, dendrite);
        let onto_soma = crate::elements::spawn_ending(&mut world, tip, soma);
        let radii = crate::rendering::compartment_radii(&world);

        let paths = connection_paths(
            &world,
            &radii,
            &Theme::default().palette(),
            Milliseconds::ZERO,
        );

        let cleft = |ending: Entity, target: Vec3, target_radius: f32| {
            let path = &paths[&ending];
            path.points.last().unwrap().distance(target)
                - target_radius
                - path.terminal.unwrap().radius
        };
        let on_dendrite = cleft(onto_dendrite, Vec3::new(5.0, 0.0, 0.0), radii[&dendrite]);
        let on_soma = cleft(onto_soma, Vec3::new(-5.0, 0.0, 0.0), NODE_RADIUS);
        assert!(on_soma > 0.0);
        assert!((on_dendrite - on_soma).abs() < 1e-4);
        assert_eq!(
            paths[&onto_dendrite].terminal.unwrap().radius,
            COMPARTMENT_TERMINAL_RADIUS
        );
    }

    #[test]
    fn a_stronger_axon_ending_has_a_bigger_terminal() {
        let terminal_radius = |strength: f64| {
            let mut world = hecs::World::new();
            let compartment_at = |world: &mut hecs::World, x: f32| {
                world.spawn((
                    Position {
                        position: Vec3::new(x, 0.0, 0.0),
                    },
                    Compartment,
                    NeuronType::Excitatory,
                ))
            };
            let tip = compartment_at(&mut world, 0.0);
            let dendrite = compartment_at(&mut world, 2.0);
            let ending = crate::elements::spawn_ending(&mut world, tip, dendrite);
            world.get::<&mut Connection>(ending).unwrap().strength = strength;
            let radii = crate::rendering::compartment_radii(&world);
            connection_paths(
                &world,
                &radii,
                &Theme::default().palette(),
                Milliseconds::ZERO,
            )[&ending]
                .terminal
                .unwrap()
                .radius
        };
        assert_eq!(terminal_radius(4.0), 2.0 * COMPARTMENT_TERMINAL_RADIUS);
        assert_eq!(
            terminal_radius(0.0),
            MIN_TERMINAL_SCALE * COMPARTMENT_TERMINAL_RADIUS
        );
    }

    #[test]
    fn a_connection_shorter_than_the_gap_has_no_tube() {
        let points = bent_line(Vec3::ZERO, Vec3::X, 0.0, SYNAPSE_GAP);
        assert_eq!(points, vec![Vec3::ZERO]);
    }

    #[test]
    fn a_dangling_connection_is_drawn_like_the_connection_it_becomes() {
        let mut world = hecs::World::new();
        let palette = crate::rendering::Theme::Light.palette();
        for element in [
            crate::elements::Element::ExcitatoryNeuron,
            crate::elements::Element::InhibitoryNeuron,
            crate::elements::Element::Stimulus(crate::stimuli::Stimulus::TouchSensor),
        ] {
            let from = element.spawn(&mut world, Vec3::ZERO);
            let to = crate::elements::Element::ExcitatoryNeuron
                .spawn(&mut world, Vec3::new(0.0, 0.0, 10.0));
            crate::elements::spawn_connection(&mut world, from, to);
            let radii = crate::rendering::compartment_radii(&world);
            let made = connection_paths(&world, &radii, &palette, Milliseconds::ZERO)
                .into_values()
                .next()
                .unwrap();
            let points = [
                Vec3::ZERO,
                Vec3::new(0.3, 0.0, 3.0),
                Vec3::new(0.3, 0.0, 6.0),
            ];
            let dangling =
                dangling_path(&world, from, &points, &palette, Milliseconds::ZERO).unwrap();
            assert_eq!(dangling.radius, made.radius, "{element:?}");
            assert_eq!(dangling.start_color, made.start_color, "{element:?}");
            let (dangling, made) = (dangling.terminal.unwrap(), made.terminal.unwrap());
            assert_eq!(dangling.shape, made.shape, "{element:?}");
            assert_eq!(dangling.radius, made.radius, "{element:?}");
            assert_eq!(dangling.direction, Vec3::Z, "{element:?}");
            world.clear();
        }
    }
}
