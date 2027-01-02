use glam::Vec3;
use hecs::Entity;
use visula::{
    ArcGeometry, ArcMaterial, Arcs, CylinderGeometry, CylinderMaterial, Cylinders, Expression,
    InstanceBuffer, LineGeometry, LineMaterial, Lines, MeshPipeline, QuadPipeline, RenderData,
    Renderable, ShadowRenderData, SphereGeometry, SphereMaterial, Spheres, Torus, TorusGeometry,
    TorusMaterial,
};

use crate::components::Milliseconds;
use crate::constants::{CONNECTION_WIDTH_PER_STRENGTH, NODE_RADIUS, TERMINAL_INSET};
use crate::editor::Bead;
use crate::note::drawing::NoteRenderer;
use crate::rendering::colors::{terminal_color, Theme};
use crate::rendering::connections::{axon_waiting, connection_being_drawn, WireRouter};
use crate::rendering::cylinders::{
    bead_ending, compartment_radii, growing_axon, growing_dendrite, growing_ending,
};
use crate::rendering::floor::create_floor;
use crate::rendering::gauges::GaugeRenderer;
use crate::rendering::ghost::{Ghost, LandingGhost};
use crate::rendering::gpu_types::{
    ArcData, ConnectionData, CylinderData, HaloData, MeterBackgroundData, Sphere, TileData,
    TorusData,
};
use crate::rendering::grid::{collect_grid, FloorGrid, GRID_DOTS};
use crate::rendering::halos::{collect_halos, create_halos};
use crate::rendering::labels::{Drawn, LabelRenderer};
use crate::rendering::lighting::{configure_lighting, set_theme_lighting, shaded};
use crate::rendering::meter_backgrounds::{
    background, collect_meter_backgrounds, create_grounds, create_meter_backgrounds,
};
use crate::rendering::scene::{collect_scene_along, shown_paths};
use crate::rendering::selection::{collect_selection, eraser_outline};
use crate::rendering::spheres::soma_sphere;
use crate::rendering::tiles::create_tiles;
use crate::rendering::tips::{collect_dangling, collect_tip};
use crate::rendering::transmitter::Landings;
use crate::stimuli::receptive_field::drawing::FIELD_SQUIRCLES;
use crate::stimuli::visual_input::drawing::PICTURE_SQUIRCLES;

pub struct EditorMarks<'a> {
    pub drawn_connection: &'a [Vec3],
    pub waiting: Option<(Vec3, Vec3)>,
    pub dangling: Option<(Entity, &'a [Vec3])>,
    pub axon: Option<(Entity, Vec3, Vec3)>,
    pub ending: Option<(Entity, Entity)>,
    pub bead: Option<Bead>,
    pub dendrite: Option<(Entity, Vec3, Vec3)>,
    pub ghost: Option<Ghost>,
    pub landing_ghosts: &'a [LandingGhost],
    pub selection: Option<Entity>,
    pub candidate: Option<Entity>,
    pub eraser: Option<Vec3>,
    pub pulled: Option<Entity>,
    pub grid: Option<FloorGrid>,
}

const SHADOW_EXTENT_PER_CAMERA_DISTANCE: f32 = 2.0;
const MIN_SHADOW_EXTENT: f32 = 50.0;
const MAX_SHADOW_EXTENT: f32 = 625.0;

pub struct SceneRenderer {
    theme: Theme,
    floor: MeshPipeline,
    meter_backgrounds: MeshPipeline,
    meter_background_buffer: InstanceBuffer<MeterBackgroundData>,
    grounds: MeshPipeline,
    ground_buffer: InstanceBuffer<MeterBackgroundData>,
    halos: MeshPipeline,
    halo_buffer: InstanceBuffer<HaloData>,
    landings: Landings,
    spheres: Spheres,
    sphere_buffer: InstanceBuffer<Sphere>,
    cylinders: Cylinders,
    cylinder_buffer: InstanceBuffer<CylinderData>,
    picture_tiles: QuadPipeline,
    picture_buffer: InstanceBuffer<TileData>,
    field_tiles: QuadPipeline,
    field_buffer: InstanceBuffer<TileData>,
    grid: QuadPipeline,
    grid_buffer: InstanceBuffer<TileData>,
    rings: Torus,
    ring_buffer: InstanceBuffer<TorusData>,
    wires: Arcs,
    wire_buffer: InstanceBuffer<ArcData>,
    wire_router: WireRouter,
    connection_lines: Lines,
    connection_spheres: Spheres,
    connection_buffer: InstanceBuffer<ConnectionData>,
    notes: NoteRenderer,
    labels: LabelRenderer,
    gauges: GaugeRenderer,
}

impl SceneRenderer {
    pub fn new(
        application: &mut visula::Application,
        theme: Theme,
    ) -> Result<SceneRenderer, visula::error::Error> {
        let sphere_buffer = InstanceBuffer::<Sphere>::new(&application.device);
        let connection_buffer = InstanceBuffer::<ConnectionData>::new(&application.device);
        let sphere = sphere_buffer.instance();
        let connection = connection_buffer.instance();

        let spheres = Spheres::new(
            &application.rendering_descriptor(),
            &SphereGeometry {
                position: sphere.position.clone(),
                radius: sphere.radius,
                color: sphere.color,
            },
            &SphereMaterial {
                color: shaded(Expression::InputColor),
            },
        )?;

        let connection_vector = connection.position_b.clone() - connection.position_a.clone();
        let connection_endpoint = connection.position_a.clone() + connection_vector.clone()
            - connection.directional.clone() * connection_vector.clone()
                / connection_vector.clone().length()
                * TERMINAL_INSET;
        let connection_lines = Lines::new(
            &application.rendering_descriptor(),
            &LineGeometry {
                start: connection.position_a.clone(),
                end: connection_endpoint.clone(),
                width: connection.strength.clone() * CONNECTION_WIDTH_PER_STRENGTH,
                color: connection.start_color.clone(),
            },
            &LineMaterial {
                color: shaded(Expression::InputColor),
            },
        )?;

        let connection_spheres = Spheres::new(
            &application.rendering_descriptor(),
            &SphereGeometry {
                position: connection_endpoint,
                radius: connection.directional.clone() * (0.5 * NODE_RADIUS),
                color: terminal_color().into(),
            },
            &SphereMaterial {
                color: shaded(Expression::InputColor),
            },
        )?;

        let wire_buffer = InstanceBuffer::<ArcData>::new(&application.device);
        let wire = wire_buffer.instance();
        let wires = Arcs::new(
            &application.rendering_descriptor(),
            &ArcGeometry {
                start: wire.start,
                end: wire.end,
                turn: wire.turn,
                width: CONNECTION_WIDTH_PER_STRENGTH.into(),
                normal: Vec3::Y.into(),
                color: wire.color,
            },
            &ArcMaterial {
                color: shaded(Expression::InputColor),
            },
        )?;

        let cylinder_buffer = InstanceBuffer::<CylinderData>::new(&application.device);
        let cylinder = cylinder_buffer.instance();
        let cylinders = Cylinders::new(
            &application.rendering_descriptor(),
            &CylinderGeometry {
                start: cylinder.start,
                end: cylinder.end,
                start_radius: cylinder.start_radius,
                end_radius: cylinder.end_radius,
                start_color: cylinder.start_color,
                end_color: cylinder.end_color,
            },
            &CylinderMaterial {
                color: shaded(Expression::InputColor),
            },
        )?;

        let picture_buffer = InstanceBuffer::<TileData>::new(&application.device);
        let picture_tiles = create_tiles(
            &application.rendering_descriptor(),
            &picture_buffer,
            PICTURE_SQUIRCLES,
        )?;
        let grid_buffer = InstanceBuffer::<TileData>::new(&application.device);
        let grid = create_tiles(&application.rendering_descriptor(), &grid_buffer, GRID_DOTS)?;
        let field_buffer = InstanceBuffer::<TileData>::new(&application.device);
        let field_tiles = create_tiles(
            &application.rendering_descriptor(),
            &field_buffer,
            FIELD_SQUIRCLES,
        )?;

        let ring_buffer = InstanceBuffer::<TorusData>::new(&application.device);
        let ring = ring_buffer.instance();
        let rings = Torus::new(
            &application.rendering_descriptor(),
            &TorusGeometry {
                position: ring.position,
                major_radius: ring.major_radius,
                minor_radius: ring.minor_radius,
                rotation: ring.rotation,
                color: ring.color,
            },
            &TorusMaterial {
                color: shaded(Expression::InputColor),
            },
        )?;

        let floor = create_floor(
            &application.rendering_descriptor(),
            &application.device,
            theme.palette().floor,
        )?;
        let meter_background_buffer =
            InstanceBuffer::<MeterBackgroundData>::new(&application.device);
        let meter_backgrounds = create_meter_backgrounds(
            &application.rendering_descriptor(),
            &application.device,
            &meter_background_buffer,
            &theme.palette(),
        )?;
        let ground_buffer = InstanceBuffer::<MeterBackgroundData>::new(&application.device);
        let grounds = create_grounds(
            &application.rendering_descriptor(),
            &application.device,
            &ground_buffer,
        )?;
        let halo_buffer = InstanceBuffer::<HaloData>::new(&application.device);
        let halos = create_halos(
            &application.rendering_descriptor(),
            &application.device,
            &halo_buffer,
        )?;
        configure_lighting(application, theme);

        Ok(SceneRenderer {
            theme,
            floor,
            meter_backgrounds,
            meter_background_buffer,
            grounds,
            ground_buffer,
            halos,
            halo_buffer,
            landings: Landings::default(),
            spheres,
            sphere_buffer,
            cylinders,
            cylinder_buffer,
            picture_tiles,
            picture_buffer,
            field_tiles,
            field_buffer,
            grid,
            grid_buffer,
            rings,
            ring_buffer,
            wires,
            wire_buffer,
            wire_router: WireRouter::default(),
            connection_lines,
            connection_spheres,
            connection_buffer,
            notes: NoteRenderer::new(application, theme)?,
            labels: LabelRenderer::new(application, theme)?,
            gauges: GaugeRenderer::new(application)?,
        })
    }

    pub fn update(
        &mut self,
        application: &mut visula::Application,
        world: &hecs::World,
        time: Milliseconds,
        theme: Theme,
        marks: EditorMarks,
    ) {
        if self.theme != theme {
            match create_floor(
                &application.rendering_descriptor(),
                &application.device,
                theme.palette().floor,
            ) {
                Ok(floor) => self.floor = floor,
                Err(error) => log::error!("Kept the floor of the last theme: {error}"),
            }
            match create_meter_backgrounds(
                &application.rendering_descriptor(),
                &application.device,
                &self.meter_background_buffer,
                &theme.palette(),
            ) {
                Ok(backgrounds) => self.meter_backgrounds = backgrounds,
                Err(error) => log::error!("Kept the meter backgrounds of the last theme: {error}"),
            }
            set_theme_lighting(application, theme);
            self.theme = theme;
        }

        let camera = &application.camera_controller.current_transform;
        application.light.shadow_center = camera.center;
        application.light.shadow_extent = (camera.distance * SHADOW_EXTENT_PER_CAMERA_DISTANCE)
            .clamp(MIN_SHADOW_EXTENT, MAX_SHADOW_EXTENT);

        let palette = theme.palette();
        let radii = compartment_radii(world);
        let paths = shown_paths(world, &radii, &palette, time);
        let landing_somas: Vec<Entity> = marks
            .landing_ghosts
            .iter()
            .map(|ghost| ghost.neuron)
            .collect();
        let mut scene = collect_scene_along(
            world,
            &radii,
            &paths,
            &palette,
            time,
            &mut self.landings,
            &landing_somas,
        );
        scene.extend(collect_tip(
            world,
            &palette,
            time,
            marks.selection,
            marks.pulled,
        ));
        if let Some((from, points)) = marks.dangling {
            scene.extend(collect_dangling(world, &palette, time, from, points));
        }
        let axon = match (marks.bead, marks.ending) {
            (Some(bead), _) => bead_ending(world, &bead, &palette, time),
            (None, Some((from, to))) => growing_ending(world, from, to, &palette, time),
            (None, None) => marks
                .axon
                .and_then(|(from, start, end)| growing_axon(world, from, start, end, &palette)),
        };
        let dendrite = marks
            .dendrite
            .and_then(|(from, start, end)| growing_dendrite(world, from, start, end, &palette));
        for grown in axon.into_iter().chain(dendrite) {
            scene.extend(grown);
        }
        scene
            .spheres
            .extend(marks.ghost.and_then(|ghost| ghost.sphere(&palette)));
        let now = crate::input::now();
        scene
            .spheres
            .extend(marks.landing_ghosts.iter().filter_map(|ghost| {
                let soma = soma_sphere(world, ghost.neuron, &palette)?;
                Some(ghost.sphere(soma, now))
            }));
        for marked in marks.selection.into_iter().chain(marks.candidate) {
            scene.extend(collect_selection(world, marked, &palette));
        }
        if let Some(center) = marks.eraser {
            scene.rings.push(eraser_outline(center, &palette));
        }
        let wires = self
            .wire_router
            .collect(world, &palette, crate::input::now());
        let mut connections = connection_being_drawn(marks.drawn_connection, &palette);
        connections.extend(
            marks
                .waiting
                .and_then(|(start, end)| axon_waiting(start, end, &palette)),
        );
        connections.extend(crate::measurement::drawing::lines(world, &palette));
        connections.extend(crate::stimuli::drawing::lines(world, &palette));

        self.sphere_buffer
            .update(&application.device, &application.queue, &scene.spheres);
        self.cylinder_buffer
            .update(&application.device, &application.queue, &scene.cylinders);
        self.picture_buffer.update(
            &application.device,
            &application.queue,
            &scene.picture_tiles,
        );
        self.field_buffer
            .update(&application.device, &application.queue, &scene.field_tiles);
        let grounds: Vec<_> = scene.grounds.iter().map(background).collect();
        self.ground_buffer
            .update(&application.device, &application.queue, &grounds);
        let grid = marks
            .grid
            .map(|grid| collect_grid(&grid, theme))
            .unwrap_or_default();
        self.grid_buffer
            .update(&application.device, &application.queue, &grid);
        self.ring_buffer
            .update(&application.device, &application.queue, &scene.rings);
        self.wire_buffer
            .update(&application.device, &application.queue, &wires);
        self.connection_buffer
            .update(&application.device, &application.queue, &connections);
        self.meter_background_buffer.update(
            &application.device,
            &application.queue,
            &collect_meter_backgrounds(world),
        );
        let mut halos = collect_halos(world, &palette);
        halos.append(&mut scene.transmitter);
        self.halo_buffer
            .update(&application.device, &application.queue, &halos);
        self.notes.update(application, world, theme);
        let drawn = Drawn {
            radii: &radii,
            paths: &paths,
            wires: &wires,
        };
        self.labels.update(application, world, theme, &drawn);
        self.gauges.update(application, world, &paths, &palette);
    }

    pub fn render(&mut self, data: &mut RenderData) {
        self.floor.render(data);
        self.grid.render(data);
        self.meter_backgrounds.render(data);
        self.grounds.render(data);
        self.halos.render(data);
        self.spheres.render(data);
        self.cylinders.render(data);
        self.picture_tiles.render(data);
        self.field_tiles.render(data);
        self.rings.render(data);
        self.wires.render(data);
        self.connection_lines.render(data);
        self.connection_spheres.render(data);
        self.notes.render(data);
        self.labels.render(data);
        self.gauges.render(data);
    }

    pub fn render_shadow(&mut self, data: &mut ShadowRenderData) {
        self.spheres.render_shadow(data);
        self.cylinders.render_shadow(data);
        self.rings.render_shadow(data);
    }
}
