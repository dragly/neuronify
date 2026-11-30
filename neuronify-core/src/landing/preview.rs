use std::collections::HashSet;

use chrono::{DateTime, Utc};
use egui::{pos2, Color32, Painter, Pos2, Rect, TextureHandle, TextureOptions};
use hecs::World;

use crate::components::{Milliseconds, Seconds};
use crate::constants::{DEFAULT_SPEED, SIMULATION_STEPS_PER_SECOND, VOLTMETER_TIME_WINDOW};
use crate::frame_clock::StepClock;
use crate::landing::raster::{tessellate_untextured_in_pixels, UnfinishedDrawing};
use crate::landing::top_down::top_down_shapes;
use crate::rendering::{circuit_bounds, Bounds, Palette, Theme};
use crate::simulation::{self, Engine};

pub const THUMBNAIL_PADDING: f32 = 10.0;
const WARM_UP_STEPS_PER_FRAME: u32 = 256;
pub const PREVIEW_FADE_IN: Seconds = Seconds(0.25);
const MAX_LIVE_PREVIEW_ENTITIES: u32 = 1000;
const STEPS_UNTIL_VOLTMETERS_ARE_DRAWN: u32 = 8;

pub struct Preview {
    pub world: World,
    pub time: Milliseconds,
    bounds: Option<Bounds>,
    pub on_screen: bool,
    pub showing: Showing,
}

pub enum Showing {
    Live {
        engine: Box<Engine>,
        clock: StepClock,
        fading_in_since: Option<Seconds>,
    },
    Still(Option<StillDrawing>),
}

impl Preview {
    pub fn new(mut world: World, mut time: Milliseconds) -> Preview {
        let showing = if world.len() <= MAX_LIVE_PREVIEW_ENTITIES {
            Showing::Live {
                engine: Box::new(Engine::starting_at(time)),
                clock: StepClock::default(),
                fading_in_since: None,
            }
        } else {
            simulation::step_simulation(
                &mut world,
                &mut Engine::starting_at(time),
                &mut time,
                STEPS_UNTIL_VOLTMETERS_ARE_DRAWN,
                None,
            );
            Showing::Still(None)
        };
        Preview {
            bounds: circuit_bounds(&world),
            world,
            time,
            on_screen: false,
            showing,
        }
    }

    pub fn warmed_up(&self) -> bool {
        self.time >= VOLTMETER_TIME_WINDOW
    }

    pub fn step(&mut self, elapsed: Seconds, physics_steps: u32) {
        if !self.on_screen {
            return;
        }
        let warmed_up = self.warmed_up();
        let Showing::Live { engine, clock, .. } = &mut self.showing else {
            return;
        };
        let simulation_steps = if warmed_up {
            clock.steps(elapsed, DEFAULT_SPEED * SIMULATION_STEPS_PER_SECOND)
        } else {
            WARM_UP_STEPS_PER_FRAME
        };
        simulation::step_simulation(
            &mut self.world,
            engine,
            &mut self.time,
            simulation_steps,
            None,
        );
        simulation::step_physics(&mut self.world, physics_steps, &HashSet::new());
    }

    pub fn paint(
        &mut self,
        painter: &Painter,
        thumbnail: Rect,
        theme: Theme,
        still_drawing_deadline: &mut Option<DateTime<Utc>>,
    ) {
        let Some(bounds) = &self.bounds else {
            return;
        };
        let warmed_up = self.warmed_up();
        match &mut self.showing {
            Showing::Live {
                fading_in_since, ..
            } => {
                if warmed_up {
                    paint_live_preview(
                        painter,
                        thumbnail,
                        &self.world,
                        bounds,
                        &theme.palette(),
                        fading_in_since,
                    );
                }
            }
            Showing::Still(drawing) => paint_still_preview(
                painter,
                thumbnail,
                &self.world,
                bounds,
                drawing,
                theme,
                still_drawing_deadline,
            ),
        }
    }
}

pub struct StillDrawing {
    size_in_pixels: [usize; 2],
    pub theme: Theme,
    texture: TextureHandle,
    unfinished: Option<UnfinishedDrawing>,
}

impl StillDrawing {
    fn is_for(&self, size_in_pixels: [usize; 2], theme: Theme) -> bool {
        self.size_in_pixels == size_in_pixels && self.theme == theme
    }
}

fn paint_live_preview(
    painter: &Painter,
    thumbnail: Rect,
    world: &World,
    bounds: &Bounds,
    palette: &Palette,
    fading_in_since: &mut Option<Seconds>,
) {
    let now = Seconds(painter.ctx().input(|input| input.time));
    let fading_in_since = *fading_in_since.get_or_insert(now);
    let opacity = ((now - fading_in_since) / PREVIEW_FADE_IN).min(1.0) as f32;
    if opacity > 0.0 {
        let mut painter = painter.clone();
        painter.multiply_opacity(opacity);
        painter.extend(top_down_shapes(
            thumbnail.shrink(THUMBNAIL_PADDING),
            world,
            bounds,
            palette,
        ));
    }
}

fn paint_still_preview(
    painter: &Painter,
    thumbnail: Rect,
    world: &World,
    bounds: &Bounds,
    still_drawing: &mut Option<StillDrawing>,
    theme: Theme,
    still_drawing_deadline: &mut Option<DateTime<Utc>>,
) {
    let pixels_per_point = painter.pixels_per_point();
    let pixels = (thumbnail.size() * pixels_per_point).round();
    let size_in_pixels = [pixels.x as usize, pixels.y as usize];
    let finished = still_drawing.as_ref().is_some_and(|drawing| {
        drawing.is_for(size_in_pixels, theme) && drawing.unfinished.is_none()
    });
    if let Some(deadline) = (!finished).then(|| still_drawing_deadline.take()).flatten() {
        if still_drawing
            .as_ref()
            .is_none_or(|drawing| !drawing.is_for(size_in_pixels, theme))
        {
            let area = Rect::from_min_size(Pos2::ZERO, thumbnail.size()).shrink(THUMBNAIL_PADDING);
            let unfinished = UnfinishedDrawing {
                mesh_in_pixels: tessellate_untextured_in_pixels(
                    top_down_shapes(area, world, bounds, &theme.palette()),
                    pixels_per_point,
                ),
                next_triangle: 0,
                premultiplied_pixels: vec![[0.0; 4]; size_in_pixels[0] * size_in_pixels[1]],
            };
            let texture = painter.ctx().load_texture(
                "preview",
                unfinished.color_image(size_in_pixels),
                TextureOptions::LINEAR,
            );
            *still_drawing = Some(StillDrawing {
                size_in_pixels,
                theme,
                texture,
                unfinished: Some(unfinished),
            });
        }
        if let Some(drawing) = still_drawing {
            if let Some(unfinished) = &mut drawing.unfinished {
                let done = unfinished.fill_triangles_until(drawing.size_in_pixels, deadline);
                drawing.texture.set(
                    unfinished.color_image(drawing.size_in_pixels),
                    TextureOptions::LINEAR,
                );
                if done {
                    drawing.unfinished = None;
                }
            }
        }
    }
    if let Some(drawing) = still_drawing {
        let whole_texture = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        painter.image(
            drawing.texture.id(),
            thumbnail,
            whole_texture,
            Color32::WHITE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elements::Element;
    use crate::examples::EXAMPLE_CATEGORIES;
    use glam::Vec3;

    #[test]
    fn small_examples_run_live_and_large_ones_are_still() {
        for example in EXAMPLE_CATEGORIES.iter().flat_map(|c| c.examples) {
            let preview = Preview::new(example.spawn().unwrap(), Milliseconds::ZERO);
            assert!(
                matches!(preview.showing, Showing::Live { .. }),
                "{}",
                example.name
            );
        }
        let mut world = World::new();
        for i in 0..=MAX_LIVE_PREVIEW_ENTITIES {
            Element::ExcitatoryNeuron.spawn(&mut world, Vec3::new(i as f32, 0.0, 0.0));
        }
        let preview = Preview::new(world, Milliseconds::ZERO);
        assert!(matches!(preview.showing, Showing::Still(_)));
    }
}
