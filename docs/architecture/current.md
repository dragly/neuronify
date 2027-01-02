# Neuronify architecture as it is

How Neuronify 2 works today, for people and agents who want to change it.
`future.md` collects changes under consideration.
In the diagrams, purple marks the neuron dynamics, orange the physics,
green what runs only natively and blue what runs only on the web.

## Which models run

Every neuron is a tree of electrical points:
a soma, and the compartments of its dendrites and axon, joined by cables.
`neuronify-engine` simulates these trees and the synapses between them
in mV, ms, nA, µS and µm, with a type for each unit (`units.rs`):

```mermaid
flowchart TB
  inputs["Spike inputs<br/>generators, touch, vision"] -->|spike| syn["Current synapses<br/>as in Neuronify 1"]
  sources["Current sources<br/>steady or alternating"]
  subgraph cell ["one neuron, one tree"]
    direction TB
    dend["Dendrites<br/>channels"] <-->|cable| soma["Soma<br/>integrate-and-fire<br/>or channels"]
    soma <-->|cable| axon["Axon<br/>Hodgkin-Huxley"]
  end
  syn -->|current| soma
  sources -->|current| soma
  soma -->|spike| syn
  axon -->|"above −20 mV<br/>at its end"| ending["Axon endings<br/>conductance synapses"]
  ending --> dend
  ending --> soma
  style cell fill:#8839ef14,stroke:#8839ef,stroke-width:2px
```

Each point follows the cable equation with the channels of its membrane:

```text
point:    C dV/dt = g_L (E_L - V) + Σ g_max m^p h^q (E - V)
                    + Σ g_axial (V_next - V) + I_inject + g_syn (E_syn - V)
gate:     x ← x∞ + (x - x∞) e^(-dt/τx), with x∞ and τx looked up by V
soma:     past threshold, clamped to a 1 ms spike up to +30 mV,
          then held at reset until the refractory period ends,
          unless it is a compartment soma, which spikes through its channels
synapse:  g ← g e^(-dt/τ), and g += w a delay after each spike
```

### Preparations and cables

The menu picks the channels (`Preparation`) and the `Temperature` per simulation:

| | Squid | Mammal |
| --- | --- | --- |
| Default temperature | 16.3 °C | 37 °C |
| Axons | 0.15 µm, Hodgkin-Huxley squid channels | 0.4 µm, cortical sodium and potassium channels |
| Dendrites | the squid channels, about half as fast | cortical sodium and potassium, A-type potassium and HCN channels |
| Compartment somas | cortical sodium and potassium | cortical sodium and potassium |

Myelinated axons alternate nearly leak-free internodes of 280 µm
with 1 µm nodes of Ranvier, and other cables are 100 µm long.
The d_lambda rule splits every cable into an odd number of segments
(0.3 of the length constant at 100 Hz).
Dendrites taper with their distance from the nearest soma when they are drawn.
A soma comes in two kinds, fixed when the neuron is made.
A point neuron's soma is a point with the neuron's capacitance and leak (0.2 nF and 100 MΩ),
or a passive sphere 20 µm across if dendrites are drawn onto it.
A compartmental neuron's soma (`CompartmentSoma`, added by `spawn_dendrites`)
is a sphere 20 µm across with 0.4 S/cm² sodium and 0.5 S/cm² potassium channels,
balanced to rest at the neuron's resting potential.
From a current source it fires from about 0.75 nA and goes silent above about 4 nA in mammals,
and from 0.5 nA to about 6.5 nA, more slowly, in squid.
It is drawn blending into each dendrite and axon through a smooth fillet,
wider at the base of longer branches, while a point neuron's soma stays a plain sphere.

### Rules and defaults

Most of these defaults can be changed in the inspector:

- Point neuron soma: threshold −55 mV, reset −80 mV, refractory period 2 ms, clamp 1000 µS.
- Compartment soma: a spike counts when the voltage climbs past −20 mV,
  and the next one only after it has fallen back below.
- Axon start: its first compartment above −20 mV fires a point neuron's soma.
- Axon ending: opens once the axon's last compartment has passed −20 mV
  and the synaptic delay has gone by (1.5 ms in squid, 0.5 ms in mammals),
  with 0.0055 µS times its strength (0 to 2), times 8 on a soma,
  or on a dendrite times the size of the cables there (about twice that for mammals),
  and 40 times more if inhibitory.
  It decays with 2 ms towards 0 mV, or 6 ms towards −70 mV if inhibitory.
  The open conductance belongs to the cell it ends on:
  when an ending is removed or moved, it stays there as a `LingeringConductance` and closes as before.
  An inhibitory ending on a dendrite stops passing spikes but barely moves its voltage,
  so each puff of its transmitter stays on the dendrite (`rendering::transmitter::patches`),
  with a shrinking area that follows the conductance it opened.
- Static connection: a current synapse of 6 nA after 5 ms,
  decaying with 2 ms or as an alpha function, negative from an inhibitory source.
  From a touch sensor, it fires its neurons at once (`ImmediateFireSynapse`).
- Learning: a static connection with `Plasticity` scales its current by a weight
  between 0 and its ceiling, changed by spike-timing-dependent plasticity.
  Each arrival weakens it by 0.0315 times a trace of the neuron's own spikes,
  and each spike of the neuron strengthens it by 0.03 times a trace of the arrivals,
  both traces decaying with 20 ms (all-to-all pairs, additive, as in Song, Miller and Abbott 2000).
  The more it has learned, the thicker and more colorful its line and the larger its end.
  Line and end turn green when it gains strength and red when it loses some,
  until the `LearningTrail` has caught up (20 ms).
  Only the associative learning and the sequence learning example have such synapses,
  with steps of 0.05 to 0.2, and the editor can't make one yet.
- Current source: 2 nA, or a sine of 0.3 nA at 50 Hz.
- Generators: regular ones fire at the exact moment within a step,
  and Poisson ones use a seeded generator whose state is saved.
  A receptive field is Poisson, at a rate set by how well the moving picture
  wired to it matches the field, and one picture can feed several fields.
  Badges on the picture reverse it and stop it. A stopped picture is dark and starts over.
- Adaptation: 0.01 µS towards rest per spike, decaying with 150 ms.
- Bursting neuron (`CalciumPlateau`): a spike starts a 3 nA plateau current that decays with 20 ms
  and is available again only gradually, recovering with 150 ms,
  and each spike opens a 0.003 µS potassium conductance towards −90 mV that decays with 150 ms.
  A press fires about 5 spikes in 20 ms, and a steady current fires bursts with pauses between them.
  Its ring shows how much of the plateau is available.
- Thalamic neuron (`LowThresholdCalcium`): the T-type calcium current of the
  integrate-and-fire-or-burst model (Smith, Cox, Sherman and Rinzel, 2000),
  0.005 µS towards 120 mV while the voltage is above −65 mV,
  inactivating with 20 ms there and recovering with 100 ms below it.
  It resets to −60 mV, so the current keeps it firing for a burst of about 6 spikes.
  Held above −65 mV, it fires one spike at a time.
  Its ring shows how much of the current is not inactivated.
- Older bursting neurons (`BurstCurrent`, Neuronify 1's): a 1.2 nA boost after a spike,
  draining linearly. Files from before version 22 and Neuronify 1 files have them,
  and the Neurons menu places them from a folded Deprecated section at its end.
  Their ring fills as the boost drains, since they burst again once it is gone.
- Touch: a press fires what is under it once (`fire_nearby`).
  Holding injects 0.3 nA into a point neuron's soma, or 0.25 ms pulses
  into a compartment or a compartment soma
  at about the rate a default integrate-and-fire neuron would fire.

### Where the models break with modelling principles

These choices improve the experience and flow of the app,
and the aim is still to make the models more realistic:

- Point neuron soma: spikes by a rule, a scripted shape held by a strong clamp,
  rather than through channels.
- Compartment soma: its sodium density is closer to an axon initial segment than a soma,
  since there is no initial segment and a soma with soma-like densities doesn't fire.
  The squid preparation gives it cortical channels too,
  because squid channels on a soma this small don't fire repeatedly.
- Axon start and endings: rules of thumb (−20 mV, a delay per preparation),
  with ending scales picked rather than derived.
- Static connections and touch sensors: inject a current or fire directly,
  as in Neuronify 1, rather than opening a conductance.
- Learning: each pairing changes the weight by several percent of its ceiling,
  many times faster than in slices, so a few presses are enough to see a synapse learn.
- Sequence learning: after Xu, Jiang, Poo and Dan (2012, Nature Neuroscience 15, 449–455),
  where a spot moved repeatedly over the visual cortex of rats, and a flash at its start
  then recalled the order. They reported no recall from the other end and did not train the reverse.
  Here five neurons connected only to their neighbors, with a refractory period of 40 ms,
  stand in for the cortex, a touch replaces the flash, and the reverse is learned too.
- Touch pulses on a compartment: timed by an integrate-and-fire formula.
- Bursting neuron: its plateau is a current that ignores the voltage,
  and the calcium behind it and the potassium conductance are two separate exponentials.
- Thalamic neuron: the T current switches on and off at a sharp −65 mV instead of a smooth curve,
  and the shallow −60 mV reset it needs makes it fire fast under a steady current.
- Both burst models are tuned for point neurons; on a compartment soma they fire only 1 to 3 spikes,
  so the Neurons menu leaves them out while it places compartmental neurons.
- Drawing: cables look thicker than they are unless true proportions are on.

## How the dynamics are integrated

The `World` holds every setting and piece of state,
and `simulation::Engine` builds a `neuronify_engine::Network` from it:
one `Tree` per cell, plus the synapses, sources, generators and voltmeter probes.

```mermaid
flowchart TB
  world[("World<br/>settings and state")] -->|"build when a<br/>setting changes"| net["<b>Engine</b><br/>Network, one tree per cell"]
  net -->|"reflect after<br/>each frame's steps"| world
  net -->|"store before a<br/>save or rebuild"| world
  net -->|"spikes and samples"| meters["meters, halos<br/>and sound"]
  classDef dynamics fill:#8839ef22,stroke:#8839ef,stroke-width:2px
  class net dynamics
```

Before each frame's steps, `Engine::sync` compares a fingerprint of the settings.
When it changes, `sync` stores the state, rebuilds and restores,
so an edit keeps voltages and pending spikes.
Positions aren't in the fingerprint, so dragging doesn't rebuild.
A loop of cables loses one cable,
and a cell that can't be built is left out with a log line.
`reflect` writes back what rendering needs (voltages, gates, time since a spike),
and `store` the rest (pending events, synapse state, the random state).

### A step

Each frame, `step_simulation` syncs, applies the touch,
moves the pictures and sets the receptive field rates (`stimuli::advance`),
and runs a number of 0.025 ms steps, each like this:

```mermaid
flowchart TB
  decay["decay synapses,<br/>adaptation and bursts"] --> deliver["deliver due events"]
  deliver --> generators["generators fire"]
  subgraph tree ["on each tree"]
    direction TB
    gates["advance gates,<br/>clamp spiking somas"] --> inputs["add synapses, sources,<br/>calcium and touch"]
    inputs --> solve["solve for the<br/>new voltages"]
    solve --> crossings["threshold crossings<br/>become spikes"]
  end
  generators --> gates
  crossings -->|"plus delay"| queue[("event queue")]
  generators -->|"plus delay"| queue
  queue -->|"when due"| deliver
  style tree fill:#8839ef14,stroke:#8839ef,stroke-width:2px
```

- Voltages: backward Euler, solved per tree in linear time (Hines' method),
  so fine segments stay stable.
- Gates: exponential Euler with the voltage from the start of the step,
  from tables in 0.1 mV steps that are rebuilt when the temperature changes.
- Synapses: exact decay factors.
- Spikes: timed within the step, then queued until their delay has passed.

A `Script` on an element lists times to press it (`simulation/script.rs`).
`step_simulation` cuts its steps where a press is due
and presses the element like the Stimulate tool does (`Engine::fire`) before the next step.
A press at time t falls on the first step that starts at or after t,
counted from the absolute simulation time,
so it lands on the same step however a frame splits its steps,
and a run rebuilt from the start presses again at the same steps.
Presses before the current time are left alone.

Spikes leave the engine as `Spike` events for the firing-rate halos (τ = 50 ms),
spike detectors, rate plots and loudspeakers.
Voltmeters read probes that sample every fourth step.

## How the spatial physics relates to the dynamics

The physics and the dynamics share only the `World` and run on their own clocks,
each turning the time since the last frame (at most 0.1 s) into whole steps:

```mermaid
flowchart TB
  frame(["time since<br/>the last frame"]) --> simclock["<b>Dynamics</b><br/>StepClock, 250 × speed/s"]
  frame --> physclock["<b>Physics</b><br/>StepClock, 250/s"]
  simclock --> sim["step_simulation<br/>unless paused"]
  physclock --> phys["step_physics<br/>also when paused"]
  sim --> world[("World")]
  phys --> world
  classDef dynamics fill:#8839ef22,stroke:#8839ef,stroke-width:2px
  classDef physics fill:#fe640b22,stroke:#fe640b,stroke-width:2px
  class simclock,sim dynamics
  class physclock,phys physics
```

At speed 1, a second on screen is 6.25 ms of simulated time, as in Neuronify 1
(the speed goes from 0.5 to 8, and is 2 by default).
The landing previews step their own worlds the same way.
Neither clock steps the scene while something hides it:
the landing screen, About, a share sheet,
or the window being out of view, as for an embed scrolled off the page.
visula draws no frames while the window is out of view (`WhenOccluded::Pause` in its run config),
and the frame clock leaves that time out when it shows again.
Cables are both the electrical and the mechanical structure,
but a cable's electrical length is fixed when it is made,
so stretching it on screen doesn't change the model.
The physics never reads voltages,
and the dynamics read positions only to find what a touch reaches.

### Forces

Each physics step (`simulation::spatial`) adds up these forces:

- Repulsion: between elements closer than two radii, found through a grid,
  except that axons don't push dendrites.
- Bending: along dendrites, straightens each pair of consecutive cables.
- Smoothing: along axons, evens each bend out towards its neighbours.
- Springs: pull each cable towards its length (two radii per 100 µm),
  and each axon ending towards its target without pulling the target.
- Gravity: pulls back down to the plane y = 0.

`integrate_motion` then updates the velocity before the position (dt = 0.001 s),
damps the velocity and keeps everything above y = 0.
Only compartments have `SpatialDynamics`, so somas and other elements push but don't move.
Compartments being drawn are held still,
and dragging a neuron moves its compartments directly (`editor/drag.rs`).
The bundled examples and tutorials are saved after `settle_physics`,
which steps the physics until nothing moves.

## How files are saved and loaded

### Loading

`load_from_bytes` tells save files (`.neuronify`)
from Neuronify 1 files (`.nfy`) by their first bytes:

```mermaid
flowchart TB
  openNative["<b>Native</b><br/>Open, command line"] --> bytes
  openWeb["<b>Web</b><br/>Open, ?file=, #scene=, embeds"] --> bytes
  bytes["load_from_bytes"] -->|"save file"| load["serialization::load"]
  bytes -->|"otherwise"| legacy["Neuronify 1 file:<br/>parse and convert"]
  stored["Library and<br/>examples"] --> load
  load -->|"older version"| upgrade["upgrade one version at a<br/>time, then copy into<br/>the app's components"]
  load -->|"newest version"| bound["clamp to bounds"]
  upgrade --> bound
  legacy --> bound
  classDef native fill:#40a02b22,stroke:#40a02b,stroke-width:2px
  classDef web fill:#1e66f522,stroke:#1e66f5,stroke-width:2px
  class openNative native
  class openWeb web
```

On the web, `update` opens a file once the browser has loaded it.
Everything opened ends in `Neuronify::open_world` with a new `Engine`.
`bounds::bound` clamps every value to the newest version's ranges,
so a broken file loads safely.
A file from a newer Neuronify does not load,
but `serialization::meta` still reads its name and description,
so its card in Your simulations shows them and says that it needs a newer Neuronify.
The bundled examples are save files written by the programs in `neuronify-core/generators`.
Each one in `examples` is marked `Vetted` or `Unvetted`.
With the `vetted-examples` feature, the landing screen leaves the unvetted ones out,
but links and `?file=` still open them.
The release builds and the snap turn it on, and the test link on GitHub Pages leaves it off.
A landing card opens its file again, so nothing carries over from its preview.
A note's `Link` opens another example,
and a Neuronify 1 tutorial's next link opens the file beside it.

### Saving

Both ways go through `Engine::store` and `serialization::save(world, time, speed, meta)`,
or `save_copy` for a copy of an example:

```mermaid
flowchart TB
  edit["an edit or a setting"] --> autosave["Autosave<br/>1.5 s after the last"]
  autosave --> library["Library"]
  library --> folder["<b>Native</b><br/>a file in the data folder"]
  library --> idb["<b>Web</b><br/>IndexedDB"]
  idb ~~~ menu["Save or Share"]
  menu --> dialog["<b>Native</b><br/>file dialog"]
  menu --> download["<b>Web</b><br/>download or share sheet"]
  classDef native fill:#40a02b22,stroke:#40a02b,stroke-width:2px
  classDef web fill:#1e66f522,stroke:#1e66f5,stroke-width:2px
  class folder,dialog native
  class idb,download web
```

Edits (`take_edited`) start the autosave timer, and so do speed and view changes
(`take_settings_changed`) for a simulation that is already in the library.
`app` also saves pending edits before it opens another circuit or the landing screen,
and when the window is hidden or closed.
On the web, each edit also writes a backup to local storage,
which `Library::poll` saves into the library on the next start.
A file opened through the dialog or a scene from an embed joins the library at once,
and an example or `?file=` only once it is edited.
An embed keeps its library in memory, so its edits are gone after a reload.
The library writes its name and description for a simulation into the file on every save,
and when it reads the files again, the name in a file wins over the file name or the IndexedDB record.
On native, it remembers which file each simulation came from,
so a file renamed by hand keeps its name in the app,
and it never writes over a file it did not write.
Failed reads and writes show in a window or the log instead of closing the app.

### The file format

A save file is a snapshot of the running simulation.
Besides the settings, it holds the voltages and gates of every point,
pending spikes and events, generator timers, the random state, velocities,
the selection, and what each meter shows (about 111 ms for a voltmeter).
It leaves out `FiringRate`, `LearningTrail`, `Gliding` and what the loudspeakers have heard,
and `serialization/current.rs` lists what it keeps:

| Bytes | Content |
| --- | --- |
| 9 | `neuronify` |
| 4 | container version, `u32` LE (19) |
| 4 | index length, `u32` LE |
| index | the kind, version and length of each part, through postcard |
| rest | the parts in the order of the index |

The meta part comes first and holds the name, the description
and the version of the Neuronify that wrote the file,
so a Neuronify that cannot read the world can still show them.
A copy of an example also holds an example part with the example's file name,
which `Autosave` keeps when the copy is reopened from the library or a file.
The world part holds what files before the container held after their version:

| Bytes | Content |
| --- | --- |
| 8 | time, `f64` LE (from version 5, in milliseconds from version 15) |
| 8 | speed, `f64` LE (from version 6) |
| rest | the `World` in hecs' column format, through postcard |

Before the container, the `u32` after `neuronify` was the world's version (1 to 18),
and those files still load.
Readers skip parts they don't know and leave them out when they save,
so a new part only holds what an older Neuronify can do without,
and anything the simulation needs goes into the world.

postcard writes a component as its position in the version's `schema!` list,
so a list is fixed once files exist.
Changing the list, a component's fields or a range in `bounds` (or a meter's or stimulus's module)
takes a new world version: a module `vN` with an upgrade
(the steps are in the doc comment of `serialization.rs`).
The newest version reads and writes the app's own components, through `serialization/current.rs`.
Older versions read into their own copies of the components,
or another version's copy where the fields are the same,
and their upgrades spell out the values they fill in instead of calling app code,
so a change elsewhere cannot change how an old file loads.
The upgrades end in the newest version's copies in `serialization/v23.rs`,
which `current::from_copies` turns into the app's components, with one arm for each.
A test saves every component and reads it back through those copies,
so it fails when an app component stops saving in the newest format:

| Version | Change |
| --- | --- |
| 2 | Adds `NoteSize`. |
| 3 | Adds `Dendrite` and `BurstCurrent`. |
| 4 | Replaces the `Inhibitory` marker with `NeuronType::Inhibitory`. |
| 5 | Stores the simulation time. |
| 6 | Stores the simulation speed. |
| 7 | Adds `Link`. |
| 8 | Adds `NeuronDisplay`. |
| 9 | Adds labels, meter ranges, the alternating current, spike detector, firing rate plot, loudspeaker and visual input, and moves a voltmeter's trace onto a wire per neuron. |
| 10 | Adds `Myelin`. |
| 11 | Lets a visual input's picture move at a set speed, stop, or be placed by hand. |
| 12 | Moves to the compartment engine: `NodeState`, `CableState`, `Cable`, `Membrane`, `ConductanceSynapse` and `SynapseState` replace `LeakyDynamics` and `CompartmentCurrent`, and `Temperature` and `Randomness` are added. |
| 13 | Adds `Preparation`. |
| 14 | Adds `ConnectionView`, `Selected` and `RowOrder`. |
| 15 | Gives every quantity a unit and counts time in milliseconds. |
| 16 | Adds `PendingEvents` and the soma diameter, clamps loaded values to `bounds`, and measures edge field angles like picture and orientation angles. |
| 17 | Adds `CompartmentSoma`, given on upgrade to neurons that have dendrites. |
| 18 | Adds `ConnectionMode`, the stroke chosen for the simulation. |
| 19 | Splits each visual input into a picture (`VisualInput`) and a receptive field (`ReceptiveFieldCell`) wired to it, and adds `ConnectionDirection`, which connections a selected neuron's rings show. |
| 20 | Adds `Script`, the times at which an element gets pressed. |
| 21 | Adds `LingeringConductance`, the conductance a removed axon ending left open. |
| 22 | Adds `CalciumPlateau` and `LowThresholdCalcium`, the currents of the bursting and thalamic neurons. Older files keep `BurstCurrent`. |
| 23 | Adds `Plasticity`, the learned weight of a static connection and the rule that changes it. Lets a visual input's picture be stopped, which turns it dark. |

## How the camera works

visula's `CameraController` eases a current transform towards a target
(a center on the ground, a fixed tilt of 6.7° from straight down, and a distance).
Neuronify turns off visula's own mouse handling and sets both from `camera.rs`,
and the editor works on the ground plane through `camera::ground_position`:

```mermaid
flowchart TB
  event["window event<br/>egui didn't take"] --> touches["handle_event<br/>and input::Touches"]
  touches -->|"press, drag"| editor["Editor, in<br/>ground coordinates"]
  touches -->|"pinch, zoom, scroll"| camera["camera.rs"]
  editor -->|"Pan"| camera
  touches -->|"let go"| inertia["Inertia"]
  inertia -->|"slide"| camera
  camera --> controller[("visula controller<br/>current, target")]
  controller -->|"ground_position"| editor
```

| Input | Function | Effect |
| --- | --- | --- |
| drag the background | `pan` | keeps the grabbed ground point under the pointer |
| pinch | `pinch` | zooms by the change in spread and follows the midpoint |
| let go of a pan or pinch | `slide` | glides on, see below |
| double tap and drag | `drag_zoom` | halves or doubles the distance per 150 points dragged |
| scroll | `scroll` | changes the distance by 10 % per line |
| open a circuit | `frame` | fits the circuit into the area the panels leave free, at a distance of 50 to 200 |

All but `scroll` set both transforms, so they act at once;
`scroll` sets only the target, so the zoom eases.
The distance stays between 5 and 200, and the view never rotates.
The editor returns a `Pan` for a drag that starts on the background with the Edit tool,
or anywhere in view mode except on a touch sensor.
The loupe doesn't move the camera; it magnifies the rendered frame around the finger.

`Inertia` (in `inertia.rs`) records where the pointer, or the midpoint of a pinch, was while it panned.
On letting go, it takes the average velocity over the last 50 ms, counting the moment of letting go,
so a finger that paused before lifting leaves the view still.
The glide then loses speed exponentially with a time constant of 0.196 s,
so it carries the view as far as its speed would in 0.196 s, as Apple Maps does,
and stops when less than half a pixel would remain.
A press that lands while the glide moves faster than 50 points per second stops it and does nothing else,
except panning if it drags.

## Where the code is

`neuronify` is the app binary, `neuronify-engine` the simulator
(which knows nothing of hecs, glam or the app), and the rest is `neuronify-core`.
[visula](https://github.com/dragly/visula) owns the window, event loop, wgpu, camera and egui,
and `Neuronify` plugs into it as a `visula::Simulation`.
An arrow means "uses", and every layer uses the model:

```mermaid
flowchart TB
  shell["Shell"] -->|"and every layer below"| screens["Screens"]
  screens --> editing["Editing"]
  screens --> files["Files"]
  screens --> simulation["Simulation"]
  screens --> rendering["Rendering"]
  editing --> simulation
  editing --> rendering
  simulation --> engine["<b>neuronify-engine</b><br/>its own crate"]
  rendering ~~~ model["Model"]
  classDef dynamics fill:#8839ef22,stroke:#8839ef,stroke-width:2px
  class engine dynamics
```

| Layer | Modules |
| --- | --- |
| Shell | `app` (owns the `World`, `Engine`, time, speed, library and autosave), `web`, `frame_clock`, `audio`, `window` |
| Screens | `input`, `camera`, `inertia`, `gui` (rail, inspector, menu, phone sheets, rings, loupe, empty-scene hints and text fields), `feedback`, `fire_hint`, `edit_hint`, `settings`, `landing` (with About), `report` (with `changes` and `dialog`), `app_icon`, `third_party`, `links`, `full_screen` |
| Editing | `editor` (with `targets`, `attach`, `drag` and `history`), `tools`, `tips`, `elements`, `dendrites` |
| Simulation | `simulation` (`engine`, `model`, `mammal`, `stimulation`, `firing_rate`, `spatial`) |
| Rendering | `rendering` (`World` to `Scene`, drawn by `SceneRenderer`) |
| Files | `serialization` (with `bounds`), `legacy`, `examples`, `library` |
| Model | `components`, `constants`, `measurement` (the meters), `stimuli`, `note` |

Each meter keeps all of it in `measurement`, one layer per file,
as in `voltmeter.rs` for Model (`ABOUT` with its name and size,
the wording of its settings, then components, recording and bounds),
`voltmeter/gui.rs` for Screens (icon, inspector rows and readout)
and `voltmeter/drawing.rs` for Rendering.
`Meter` reaches them with one `match` for each thing a meter does,
in `measurement.rs`, `measurement/gui.rs` and `measurement/drawing.rs`,
and recording, bounds and drawing go through `Meter::ALL` in its order.
The compiler points at each match, but not at a meter left out of `Meter::ALL`.
Such a meter is missing from the rail, so it shows the first time anyone tries to place it.

The stimuli follow the same shape in `stimuli`, with `Stimulus` and `Stimulus::ALL`
(current source, alternating current, touch sensor, regular and random spikes,
visual input and receptive field), one file and folder per stimulus.
`stimuli.rs` also holds what several stimuli share:
`CurrentClamp` for both current sources,
`current_at` for the current either one injects at a given time (it colours their connections and particles),
`GeneratorDynamics` for everything that fires,
the square frame of the picture and the receptive field, and their bounds.
A regular or random spike generator has no `drawing.rs`,
since both are drawn as a soma inside a ring by `stimuli/drawing.rs`.

A note is a single kind, so `note.rs` holds its name, components, bounds and `note::builder`
without an enum, `note/gui.rs` its icon and text field,
and `note/drawing.rs` the `NoteRenderer`, which keeps its own pipelines and glyph atlas.
Labels use its font and the plane it lays text on.

Editing and Rendering also read the clock in `input`,
and a few modules reach past the arrows:

- `rendering`: `elements` for the ghost, `editor` for `Bead` and the glide time,
  `tips` for the tip on a selected neuron,
  and `simulation::model` for radii and ending scales.
- `serialization`: `tools` for `ConnectionMode`, which files keep from version 18.
- `measurement`: the engine's spikes and probes, and `within` from `serialization::bounds`.
- `measurement` and `stimuli`: `Setting` from `settings`, for the wording of their settings,
  while `settings` keeps the wording that several kinds share (neurons, synapses, channels, temperature).
- `stimuli`: the engine, to set receptive field rates,
  and `within`, `turned` and `elapsed` from `serialization::bounds`.
- `simulation::model`: temperature ranges from `serialization::bounds`.
- `landing`, `links` and `full_screen`: `web`, and `landing` also `frame_clock`.

### Components

Each element is an entity with `Position`, `Deletable` and a bundle
from `elements.rs`, `Stimulus::builder`, `Meter::builder` or `note::builder`.
A connection is an entity with a `Connection` (`from`, `to`, `strength`, `directional`)
and a component for its kind.
The main components:

| Entity | Components |
| --- | --- |
| Neuron | `LeakyNeuron`, `NodeState`, `LeakCurrent`, `NeuronType`, `Label`, maybe `AdaptationCurrent`, `CalciumPlateau`, `LowThresholdCalcium` or (in older files) `BurstCurrent`, `CompartmentSoma` if compartmental, and `LingeringConductance` while a removed axon ending's conductance closes |
| Compartment | `Compartment`, `NodeState`, `NeuronType`, `SpatialDynamics`, maybe `Dendrite` and `LingeringConductance` |
| Cable | `Cable`, `Membrane`, maybe `Myelin`, and `CableState` once it has run |
| Axon ending | `ConductanceSynapse`, `SynapseState` |
| Static connection | `CurrentSynapse`, maybe with `Plasticity`, or `ImmediateFireSynapse` from a touch sensor |
| Spike input | `GeneratorDynamics` and `TouchSensor`, `RegularSpikeGenerator`, `PoissonGenerator` or `ReceptiveFieldCell` |
| Picture | `VisualInput`, wired to its receptive fields by a `Connection` without a kind |
| Current source | `CurrentClamp`, maybe `AlternatingCurrent` |
| Meter | `Voltmeter`, `SpikeDetector`, `RatePlot` or `Loudspeaker`, with their settings |
| Meter wire | `VoltageSeries` or `SpikeTrain` |
| Note | `Annotation`, `NoteSize`, maybe `Link` |
| Settings | `NeuronDisplay`, `ConnectionView`, `ConnectionDirection`, `ConnectionMode`, `Temperature`, `Preparation`, `Randomness`, each on its own entity (the `Setting` trait) |

A new component may have to go in several places:

- `elements`, `Stimulus::builder`, `Meter::builder` or `note::builder`, and `legacy::convert`,
  which spawn what the editor places and what `.nfy` files contain.
- An arm in `copy_edited` in `editor/history.rs`, which matches every saved component:
  copied if an edit can change it, so undo brings it back,
  and in `keep_simulated` too if the simulation also changes it.
  `report::changes` uses the same two to tell what a copy of an example changed.
- `Fingerprint::of`, if the engine builds from it, or the network won't rebuild.
- A new save version and its arm in `serialization/current.rs`, if files should keep it.

### A frame

visula passes each window event that egui doesn't take to `app::handle_event`,
and on each redraw it calls `update`, renders, and calls `gui` last.
`update` does this, in order:

1. ticks the clocks,
2. on the web, opens a file the browser loaded, shows a share that failed,
   and lets an embed's canvas take the wheel and touches or leave them to the page,
3. polls the library and autosaves edits that are due,
4. clears the selection after a tap on the background, once a double tap is ruled out,
5. delivers a touch press held back for a possible second finger,
6. grabs what a hold picks, attaches a stroke that has paused long enough on a neuron
   (to chain or fan out), and moves the hold and attach rings,
7. fires what a press touched,
8. unless the landing screen, About or the share sheet covers the circuit,
   steps the simulation (unless paused), plays what the loudspeakers heard,
   and steps the physics,
9. steps the visible landing previews,
10. glides the camera after a pan or pinch, or frames a newly opened circuit instead,
11. times the hint that points at Stimulate when connected neurons stay silent,
    lands the ghost on each neuron just placed, swings the ghost under the pointer,
    prepares the loupe and hands the `World` to `SceneRenderer::update`.

`Feedback` in `feedback.rs` keeps what the pointer leaves on screen between frames:
the hold and attach rings, the loupe, the ghost and the neurons it lands on,
along with the ticks a phone gives for them.
It reads the editor, the `World` and the mouse through a `Pointer` of shared references,
so it can't change them, and `app` passes in what the editor did,
such as a grab, a neuron placed or an ending attached.
`gui::paint_loupe` and `paint_hold_ring` draw what it decides.

`LandingScreen::show` and `Gui::show` return what was picked for `app` to carry out,
so a choice shows from the next frame.

Send feedback… in the menu opens `ReportDialog` over the circuit.
For a copy of an example, `report::changes` compares the `World` with the example's file,
and `Report` turns that, the build and a comment into the text that Copy puts on the clipboard
and Open issue puts in a new GitHub issue.
`links` copies and opens links on a click, and on the web at the pointer's release,
since Safari allows both only while the browser handles the event.

### Embedded on a web page

`embed.js` in the web build starts Neuronify in each `<canvas data-neuronify="file.neuronify">`
on a page when it scrolls near.
Each canvas runs its own wasm instance, since winit allows one event loop per instance,
but the page fetches and compiles the wasm once.
A post-build hook writes the build's hashed file names and the wasm's size into `embed.js`.
`embed.js` wraps each canvas in a `neuronify-embed` element
whose shadow root covers it with the loading tile of `index.html`,
so the page's styles and the tile's stay apart
(both take the tile from `loading-tile.css` and `loading-tile.js`).
`web::start` finds the canvas that is starting, marks it loading and fetches its file,
and `Start::Embed` runs Neuronify there without the landing screen and with a library in memory.
The first frame after the file has loaded marks the canvas running, and the tile fades out.
Until then the embed asks for frames even out of view,
so one that starts just below the visible part of the page is ready when it scrolls in.
While the tool only views, `Gui` folds an embed to an Edit and a Full screen button,
and the canvas leaves the wheel, drags and pinches to the page.
The app takes the phone layout below 640 × 560 points,
but an embed in a page goes by its width alone,
so one in an article column gets the desktop rail and inspector at the default 400 px.
Its rail keeps the elements behind Add, which lists them beside the rail,
and has no hide button, so that it fits.
Full screen uses the browser's fullscreen for the canvas,
or makes the canvas fill the window where the browser has none (iPhones).
Open in Neuronify, in an embed's menu, opens the app beside `embed.js` in a new tab
with the scene as it is, base64 after `#scene=` in the address.
While the menu is open, the embed saves that address every frame,
so the tab can open at the pointer's release.
The app adds such a scene to the library at once and takes it out of the address.

### Tests

Tests sit next to the code: `gui/tests.rs` drives the panels without a GPU,
and `simulation/engine.rs` tests how dendrites and axons behave.
The engine has its own tests.
`neuronify-core/tests` runs the bundled examples, labs and tutorial headlessly:
`stories.rs` checks that each file still tells the story recorded in `tests/stories`
and fires the same after saving and reopening,
`laws.rs` that a stronger current makes every kind of neuron fire harder,
and `save_files.rs` that a file from a newer Neuronify shows its name but doesn't open.
`app`, `camera` and `SceneRenderer` have none.

## Keeping this up to date

Update this file in the commit that changes what it describes.
Keep each diagram readable on a phone (about eight boxes, two or three side by side),
and use colour only to group nodes.
This prints the modules each file imports from the crate, to check the code map against:

```sh
top=$(grep -oE '^(pub )?mod [a-z_]+' neuronify-core/src/lib.rs | awk '{print $NF}')
for f in $(git ls-files 'neuronify-core/src/*.rs' | grep -v tests.rs); do
  echo "${f#neuronify-core/src/}: $(sed -E '/^mod [a-z_]*tests \{/,$d' "$f" | tr '\n' ' ' |
    grep -oE 'crate::(\{[^}]*\}|[a-z_]+)' | sed -E 's/^crate:://; s/[{}]//g' | tr ',' '\n' |
    sed -E 's/^ *([a-z_]+).*/\1/' | grep -xF "$top" | sort -u | tr '\n' ' ')"
done
```

The rest was read by hand from `main` at 1e7f7887, checked against the changes up to c524a45c,
and may miss details.
`git log c524a45c.. -- neuronify-core/src neuronify-engine/src` shows what has changed since.
