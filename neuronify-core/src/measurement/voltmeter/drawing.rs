use crate::components::*;
use crate::constants::*;
use crate::measurement::drawing::{row_titles, Title};
use crate::measurement::frame::{measured, Corner, Frame};
use crate::measurement::voltmeter::{voltage_text, VoltageSeries, Voltmeter, VoltmeterRange};
use crate::rendering::colors::{self, Palette};
use crate::rendering::gpu_types::ConnectionData;
use hecs::Entity;

const LINE_STRENGTH: f32 = 0.3;
const LEVEL_STRENGTH: f32 = 0.15;
const LEVEL_FADE: f32 = 0.3;
const DASH: f32 = 0.3;
const DASH_PERIOD: f32 = 0.5;

fn visible_tail<T>(
    oldest_first: impl DoubleEndedIterator<Item = T>,
    is_visible: impl Fn(&T) -> bool,
) -> Vec<T> {
    let mut tail: Vec<T> = oldest_first.rev().take_while(is_visible).collect();
    tail.reverse();
    tail
}

fn line(position_a: glam::Vec3, position_b: glam::Vec3, color: glam::Vec3) -> ConnectionData {
    ConnectionData {
        position_a,
        position_b,
        strength: LINE_STRENGTH,
        directional: 0.0,
        start_color: color,
        end_color: color,
        _padding: Default::default(),
    }
}

fn levels(
    world: &hecs::World,
    neuron: Entity,
    range: &VoltmeterRange,
) -> Vec<(f32, Millivolts, &'static [Corner])> {
    let Ok(neuron) = world.get::<&LeakyNeuron>(neuron) else {
        return Vec::new();
    };
    let threshold: &'static [Corner] = &[Corner::BottomLeft, Corner::TopLeft];
    let rest: &'static [Corner] = &[Corner::BottomRight, Corner::TopRight];
    [
        (neuron.threshold, threshold),
        (neuron.resting_potential, rest),
    ]
    .into_iter()
    .filter(|(voltage, _)| (range.minimum..=range.maximum).contains(voltage))
    .map(|(voltage, anchors)| {
        let up = ((voltage - range.minimum) / (range.maximum - range.minimum)) as f32;
        (up, voltage, anchors)
    })
    .collect()
}

fn dashed(start: glam::Vec3, end: glam::Vec3, color: glam::Vec3) -> Vec<ConnectionData> {
    let length = start.distance(end);
    let dashes = (length / DASH_PERIOD).floor() as usize;
    (0..dashes)
        .map(|dash| {
            let from = dash as f32 * DASH_PERIOD;
            ConnectionData {
                strength: LEVEL_STRENGTH,
                ..line(
                    start.lerp(end, from / length),
                    start.lerp(end, (from + DASH) / length),
                    color,
                )
            }
        })
        .collect()
}

pub fn titles(world: &hecs::World, meter: Entity, frame: &Frame) -> Vec<Title> {
    let range = world
        .get::<&VoltmeterRange>(meter)
        .map(|range| (*range).clone())
        .unwrap_or_default();
    let mut titles = row_titles(world, meter, frame, &[Corner::TopRight]);
    titles.push(Title {
        text: format!("{:.0} ms", VOLTMETER_TIME_WINDOW.0),
        at: frame.corner(Corner::BottomRight),
        anchors: &[Corner::BottomRight],
    });
    let measured = measured(world, meter);
    for (index, (_, neuron)) in measured.iter().enumerate() {
        let row = frame.row(index, measured.len());
        let ends: [(Millivolts, &'static [Corner]); 2] = [
            (range.maximum, &[Corner::TopLeft]),
            (range.minimum, &[Corner::BottomLeft]),
        ];
        for (voltage, anchors) in ends {
            titles.push(Title {
                text: voltage_text(voltage),
                at: row.corner(anchors[0]),
                anchors,
            });
        }
        for (up, voltage, anchors) in levels(world, *neuron, &range) {
            let right = if anchors[0].is_right() { 1.0 } else { 0.0 };
            titles.push(Title {
                text: voltage_text(voltage),
                at: row.point(right, up),
                anchors,
            });
        }
    }
    titles
}

pub fn collect_voltmeter_traces(world: &hecs::World, palette: &Palette) -> Vec<ConnectionData> {
    let mut result = Vec::new();
    for (voltmeter, (position, size, range)) in world
        .query::<(Entity, (&Position, &MeterSize, Option<&VoltmeterRange>))>()
        .with::<&Voltmeter>()
        .iter()
    {
        let frame = Frame::new(position.position, size);
        let corners = [
            Corner::TopLeft,
            Corner::TopRight,
            Corner::BottomRight,
            Corner::BottomLeft,
        ]
        .map(|corner| frame.corner(corner));
        for (index, &corner) in corners.iter().enumerate() {
            result.push(line(
                corner,
                corners[(index + 1) % corners.len()],
                colors::frame_color(),
            ));
        }
        let range = range.cloned().unwrap_or_default();
        let measured = measured(world, voltmeter);
        for (index, (wire, neuron)) in measured.iter().enumerate() {
            let row = frame.row(index, measured.len());
            if index > 0 {
                result.push(line(
                    row.corner(Corner::TopLeft),
                    row.corner(Corner::TopRight),
                    colors::frame_color(),
                ));
            }
            let faint = palette
                .meter_background
                .lerp(palette.voltmeter_spike, LEVEL_FADE);
            for (up, _, _) in levels(world, *neuron, &range) {
                result.extend(dashed(row.point(0.0, up), row.point(1.0, up), faint));
            }
            let Ok(series) = world.get::<&VoltageSeries>(*wire) else {
                continue;
            };
            let (low, high) = (range.minimum, range.maximum);
            let color = palette.measured(world, *neuron);
            result.extend(trace(
                &row,
                &series,
                low,
                high,
                color,
                palette.voltmeter_spike,
            ));
        }
    }
    result
}

fn trace(
    row: &Frame,
    series: &VoltageSeries,
    low: Millivolts,
    high: Millivolts,
    color: glam::Vec3,
    spike_color: glam::Vec3,
) -> Vec<ConnectionData> {
    let mut result = Vec::new();
    let Some(latest_time) = series.measurements.last().map(|m| m.time) else {
        return result;
    };
    let start_time = latest_time - VOLTMETER_TIME_WINDOW;
    let is_visible = |time: Milliseconds| (start_time..=latest_time).contains(&time);
    let visible = visible_tail(
        series.measurements.iter().map(|m| (m.time, m.voltage)),
        |&(time, _)| is_visible(time),
    );
    let span = (high - low).max(Millivolts(1e-9));
    let at = |time: Milliseconds, voltage: Millivolts| {
        row.point(
            ((time - start_time) / VOLTMETER_TIME_WINDOW) as f32,
            ((voltage - low) / span).clamp(0.0, 1.0) as f32,
        ) + glam::Vec3::Y * CURVE_LIFT
    };
    for spike_time in visible_tail(series.spike_times.iter().copied(), |&time| is_visible(time)) {
        let right = ((spike_time - start_time) / VOLTMETER_TIME_WINDOW) as f32;
        result.push(line(
            row.point(right, 1.0),
            row.point(right, 0.0),
            spike_color,
        ));
    }
    for pair in visible.windows(2) {
        let (t0, v0) = pair[0];
        let (t1, v1) = pair[1];
        result.push(line(at(t0, v0), at(t1, v1), color));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: f64 = 1e-4;
    const LOW: Millivolts = Millivolts(-100.0);
    const HIGH: Millivolts = Millivolts(50.0);
    const TRACE: Vec3 = Vec3::new(0.2, 0.4, 0.9);
    const SPIKE: Vec3 = Vec3::new(0.6, 0.65, 0.9);
    use crate::measurement::voltmeter::{RollingWindow, VoltageMeasurement};
    use crate::measurement::Meter;
    use crate::rendering::colors::{paler, Theme};
    use glam::Vec3;
    use hecs::World;

    fn drawn(series: &VoltageSeries) -> Vec<ConnectionData> {
        trace(&row(), series, LOW, HIGH, TRACE, SPIKE)
    }

    fn trace_from_full_copy(
        row: &Frame,
        series: &VoltageSeries,
        low: Millivolts,
        high: Millivolts,
    ) -> Vec<ConnectionData> {
        let measurements: Vec<(Milliseconds, Millivolts)> = series
            .measurements
            .iter()
            .map(|m| (m.time, m.voltage))
            .collect();
        let Some(&(latest_time, _)) = measurements.last() else {
            return Vec::new();
        };
        let start_time = latest_time - VOLTMETER_TIME_WINDOW;
        let at = |time: Milliseconds, voltage: Millivolts| {
            row.point(
                ((time - start_time) / VOLTMETER_TIME_WINDOW) as f32,
                ((voltage - low) / (high - low)).clamp(0.0, 1.0) as f32,
            ) + Vec3::Y * CURVE_LIFT
        };
        let visible: Vec<_> = measurements
            .iter()
            .filter(|(time, _)| *time >= start_time)
            .collect();
        let mut result = Vec::new();
        for &spike_time in &series.spike_times {
            if spike_time < start_time || spike_time > latest_time {
                continue;
            }
            let right = ((spike_time - start_time) / VOLTMETER_TIME_WINDOW) as f32;
            result.push(line(row.point(right, 1.0), row.point(right, 0.0), SPIKE));
        }
        result.extend(
            visible
                .windows(2)
                .map(|pair| line(at(pair[0].0, pair[0].1), at(pair[1].0, pair[1].1), TRACE)),
        );
        result
    }

    fn series(samples: impl Iterator<Item = (f64, f64)>, spike_times: Vec<f64>) -> VoltageSeries {
        let mut measurements = RollingWindow::new(3000);
        for (seconds, voltage) in samples {
            measurements.push(VoltageMeasurement {
                voltage: Millivolts(voltage),
                time: Seconds(seconds).to_milliseconds(),
            });
        }
        VoltageSeries {
            measurements,
            spike_times: spike_times
                .into_iter()
                .map(|seconds| Seconds(seconds).to_milliseconds())
                .collect(),
        }
    }

    fn bytes(data: &[ConnectionData]) -> &[u8] {
        bytemuck::cast_slice(data)
    }

    fn row() -> Frame {
        Frame::new(
            Vec3::new(1.0, 0.0, 0.0),
            &MeterSize {
                width: 6.0,
                height: 3.0,
            },
        )
    }

    #[test]
    fn a_trace_matches_one_drawn_from_a_full_copy() {
        let more_samples_than_capacity =
            || (0..5000).map(|i| (i as f64 * SAMPLE, -70.0 + (i as f64 * 0.01).sin()));
        let spikes: Vec<f64> = (0..5000).step_by(37).map(|i| i as f64 * SAMPLE).collect();
        let full = series(more_samples_than_capacity(), spikes);
        let drawn = drawn(&full);
        assert!(drawn.len() > 1000);
        assert_eq!(
            bytes(&drawn),
            bytes(&trace_from_full_copy(&row(), &full, LOW, HIGH))
        );
    }

    #[test]
    fn a_trace_ignores_history_newer_than_the_latest_measurement() {
        let saved_until_5_s = (0..2000).map(|i| (5.0 - (2000 - i) as f64 * SAMPLE, -60.0));
        let recorded_after_loading_at_0 =
            || (0..500).map(|i| (i as f64 * SAMPLE, -65.0 + i as f64 * 0.01));
        let new_spikes = vec![0.01, 0.02];
        let loaded = series(
            saved_until_5_s.chain(recorded_after_loading_at_0()),
            [vec![4.95, 4.99], new_spikes.clone()].concat(),
        );
        let fresh = series(recorded_after_loading_at_0(), new_spikes);
        let expected = drawn(&fresh);
        assert_eq!(bytes(&drawn(&loaded)), bytes(&expected));
        assert_ne!(
            bytes(&trace_from_full_copy(&row(), &loaded, LOW, HIGH)),
            bytes(&expected)
        );
    }

    #[test]
    fn each_measured_neuron_gets_a_row_from_the_top_in_the_order_it_was_added() {
        let mut world = World::new();
        let neurons = [0.0, 5.0, 10.0].map(|z| {
            world.spawn((
                Position {
                    position: Vec3::new(-10.0, 0.0, z),
                },
                NodeState::default(),
            ))
        });
        let voltmeter = Meter::Voltmeter.spawn_measuring(&mut world, neurons[0], Vec3::ZERO);
        for &neuron in &neurons[1..] {
            Meter::Voltmeter.wire(&mut world, neuron, voltmeter);
        }
        let frame = Frame::of(&world, voltmeter).unwrap();
        for (index, (wire, neuron)) in measured(&world, voltmeter).into_iter().enumerate() {
            assert_eq!(neuron, neurons[index]);
            let rising = (0..10).map(|i| (i as f64 * SAMPLE, -100.0 + i as f64 * 150.0 / 9.0));
            *world.get::<&mut VoltageSeries>(wire).unwrap() = series(rising, vec![]);
        }
        let palette = Theme::default().palette();
        let traces = collect_voltmeter_traces(&world, &palette);
        let separators = 2;
        let segments = 9;
        assert_eq!(traces.len(), 4 + separators + 3 * segments);
        let rising: Vec<ConnectionData> = traces
            .into_iter()
            .filter(|line| line.start_color == palette.excitatory)
            .collect();
        for (index, row_trace) in rising.chunks(segments).enumerate() {
            let row = frame.row(index, 3);
            let lowest = row_trace.first().unwrap().position_a;
            let highest = row_trace.last().unwrap().position_b;
            assert!((lowest.x - row.bottom_left.x).abs() < 1e-4, "row {index}");
            assert!(
                (highest.x - (row.bottom_left.x + row.height)).abs() < 1e-4,
                "row {index}"
            );
        }
    }

    #[test]
    fn the_range_sets_the_bottom_and_top_of_each_chart() {
        let mut world = World::new();
        let neuron = world.spawn((Position {
            position: Vec3::new(-10.0, 0.0, 0.0),
        },));
        let voltmeter = Meter::Voltmeter.spawn_measuring(&mut world, neuron, Vec3::ZERO);
        *world.get::<&mut VoltmeterRange>(voltmeter).unwrap() = VoltmeterRange {
            minimum: Millivolts(-80.0),
            maximum: Millivolts(-40.0),
        };
        let (wire, _) = measured(&world, voltmeter)[0];
        *world.get::<&mut VoltageSeries>(wire).unwrap() = series(
            [(0.0, -80.0), (SAMPLE, -60.0), (2.0 * SAMPLE, 0.0)].into_iter(),
            vec![],
        );
        let frame = Frame::of(&world, voltmeter).unwrap();
        let traces = collect_voltmeter_traces(&world, &Theme::default().palette());
        let [bottom, middle] = [traces[4].position_a, traces[4].position_b];
        let top = traces[5].position_b;
        assert!((bottom.x - frame.bottom_left.x).abs() < 1e-4);
        assert!((middle.x - (frame.bottom_left.x + frame.height * 0.5)).abs() < 1e-4);
        assert!((top.x - (frame.bottom_left.x + frame.height)).abs() < 1e-4);
    }

    #[test]
    fn a_range_without_height_still_draws_inside_the_chart() {
        let mut world = World::new();
        let neuron = world.spawn((Position {
            position: Vec3::new(-10.0, 0.0, 0.0),
        },));
        let voltmeter = Meter::Voltmeter.spawn_measuring(&mut world, neuron, Vec3::ZERO);
        *world.get::<&mut VoltmeterRange>(voltmeter).unwrap() = VoltmeterRange {
            minimum: Millivolts(-60.0),
            maximum: Millivolts(-60.0),
        };
        let (wire, _) = measured(&world, voltmeter)[0];
        *world.get::<&mut VoltageSeries>(wire).unwrap() = series(
            [(0.0, -80.0), (SAMPLE, -60.0), (2.0 * SAMPLE, 0.0)].into_iter(),
            vec![],
        );
        let traces = collect_voltmeter_traces(&world, &Theme::default().palette());
        assert!(traces.len() > 4);
        assert!(traces
            .iter()
            .all(|line| line.position_a.is_finite() && line.position_b.is_finite()));
    }

    #[test]
    fn each_trace_takes_the_colour_of_its_neuron_and_spikes_the_spike_colour() {
        let mut world = World::new();
        let inhibitory = world.spawn((
            Position {
                position: Vec3::new(0.0, 0.0, 0.0),
            },
            NeuronType::Inhibitory,
        ));
        let dendrite = world.spawn((
            Position {
                position: Vec3::new(-5.0, 0.0, 0.0),
            },
            NeuronType::Excitatory,
            Dendrite,
        ));
        let voltmeter =
            Meter::Voltmeter.spawn_measuring(&mut world, inhibitory, Vec3::new(5.0, 0.0, 10.0));
        Meter::Voltmeter.wire(&mut world, dendrite, voltmeter);
        for (wire, _) in measured(&world, voltmeter) {
            *world.get::<&mut VoltageSeries>(wire).unwrap() =
                series([(0.0, -70.0), (SAMPLE, -60.0)].into_iter(), vec![SAMPLE]);
        }
        let palette = Theme::Dark.palette();
        let line_colors: Vec<Vec3> = collect_voltmeter_traces(&world, &palette)[4..]
            .iter()
            .map(|line| line.start_color)
            .collect();
        assert_eq!(
            line_colors,
            [
                palette.voltmeter_spike,
                palette.inhibitory,
                colors::frame_color(),
                palette.voltmeter_spike,
                paler(palette.excitatory),
            ]
        );
    }

    fn measuring_a_neuron(range: VoltmeterRange) -> (World, Entity, Frame) {
        let mut world = World::new();
        let neuron = crate::elements::Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
        let voltmeter = Meter::Voltmeter.spawn_measuring(&mut world, neuron, Vec3::X * 10.0);
        *world.get::<&mut VoltmeterRange>(voltmeter).unwrap() = range;
        let frame = Frame::of(&world, voltmeter).unwrap();
        (world, voltmeter, frame)
    }

    fn dashes(world: &World) -> Vec<ConnectionData> {
        collect_voltmeter_traces(world, &Theme::default().palette())
            .into_iter()
            .filter(|line| line.strength == LEVEL_STRENGTH)
            .collect()
    }

    #[test]
    fn the_threshold_and_resting_potential_are_dashed_lines_marked_with_their_values() {
        let (world, voltmeter, frame) = measuring_a_neuron(VoltmeterRange {
            minimum: Millivolts(-90.0),
            maximum: Millivolts(-40.0),
        });
        let heights: Vec<f32> = dashes(&world)
            .iter()
            .flat_map(|dash| [dash.position_a.x, dash.position_b.x])
            .collect();
        let threshold = frame.point(0.0, 0.7);
        let rest = frame.point(1.0, 0.4);
        assert!(heights.len() > 20);
        assert!(heights
            .iter()
            .all(|&x| (x - threshold.x).abs() < 1e-4 || (x - rest.x).abs() < 1e-4));
        assert!(heights.iter().any(|&x| (x - rest.x).abs() < 1e-4));
        let titles: Vec<(String, Vec3, Corner)> = titles(&world, voltmeter, &frame)
            .into_iter()
            .map(|title| (title.text, title.at, title.anchors[0]))
            .collect();
        let close = |a: Vec3, b: Vec3| a.distance(b) < 1e-4;
        let has = |text: &str, at: Vec3, anchor: Corner| {
            titles
                .iter()
                .any(|title| title.0 == text && close(title.1, at) && title.2 == anchor)
        };
        assert!(has("\u{2212}55 mV", threshold, Corner::BottomLeft));
        assert!(has("\u{2212}70 mV", rest, Corner::BottomRight));
        assert!(has(
            "\u{2212}40 mV",
            frame.corner(Corner::TopLeft),
            Corner::TopLeft
        ));
        assert!(has(
            "\u{2212}90 mV",
            frame.corner(Corner::BottomLeft),
            Corner::BottomLeft
        ));
        assert!(has(
            "111 ms",
            frame.corner(Corner::BottomRight),
            Corner::BottomRight
        ));
    }

    #[test]
    fn a_level_outside_the_range_gets_no_line_and_no_value() {
        let (world, voltmeter, frame) = measuring_a_neuron(VoltmeterRange {
            minimum: Millivolts(-60.0),
            maximum: Millivolts(50.0),
        });
        let dashes = dashes(&world);
        assert!(!dashes.is_empty());
        let threshold = frame.point(0.0, 5.0 / 110.0);
        assert!(dashes
            .iter()
            .all(|dash| (dash.position_a.x - threshold.x).abs() < 1e-4));
        let texts: Vec<String> = titles(&world, voltmeter, &frame)
            .into_iter()
            .map(|title| title.text)
            .collect();
        assert_eq!(texts, ["111 ms", "50 mV", "\u{2212}60 mV", "\u{2212}55 mV"]);
    }

    #[test]
    fn the_curve_lies_over_the_spike_lines() {
        let spiking = series(
            [(0.0, -70.0), (SAMPLE, 40.0), (2.0 * SAMPLE, -70.0)].into_iter(),
            vec![SAMPLE],
        );
        let lines = drawn(&spiking);
        let (spikes, curve): (Vec<&ConnectionData>, Vec<_>) =
            lines.iter().partition(|line| line.start_color == SPIKE);
        assert_eq!((spikes.len(), curve.len()), (1, 2));
        let spike_height = spikes[0].position_a.y;
        assert!(curve
            .iter()
            .all(|line| line.position_a.y > spike_height && line.position_b.y > spike_height));
        assert_eq!(lines.last().unwrap().start_color, TRACE);
    }
}
