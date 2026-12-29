//! PipeWire input adapter: lists the capture ports (one entry per channel of
//! each hardware or virtual source) and captures **one channel** of one
//! source at a time, handing mono `f32` blocks to a sink closure.
//!
//! What this module does not do, by design:
//! - it never changes global settings (quantum, rate, defaults, volumes);
//! - it never creates outputs or links back to an output (no extra return);
//! - it never falls back to another source: if the chosen one disappears the
//!   capture stops and the caller waits for it to come back;
//! - it never sums channels: stereo devices are captured with their own
//!   layout (`stream.dont-remix`) and a single channel is picked.
//!
//! The capture stream asks for a modest latency (`node.latency`, 1024/48000
//! by default) so it never pushes the graph to a smaller quantum than what
//! Mixer and Recorder already use: the graph runs at the smallest request,
//! and ours is not smaller.
use pipewire as pw;
use pw::{properties::properties, spa, stream::StreamState, types::ObjectType};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc, sync::mpsc};

/// One channel of a source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    /// `node.name`: persistent across sessions and replugging.
    pub node_name: String,
    /// `node.description` shown to the user.
    pub description: String,
    /// Channel index (0-based) in the node's layout.
    pub channel: u32,
    /// Channels of the node.
    pub channels: u32,
    /// Channel position, e.g. `FL`, `FR`, `AUX0`, `MONO`.
    pub position: String,
}

impl Port {
    /// Persistent identifier: `node.name` + channel position.
    pub fn key(&self) -> String {
        port_key(&self.node_name, &self.position)
    }
}

pub fn port_key(node_name: &str, position: &str) -> String {
    format!("{node_name}#{position}")
}

/// Mono samples of the picked channel, called on the PipeWire thread for
/// every block. Must not block.
pub type SampleSink = Box<dyn FnMut(&[f32]) + Send>;

pub struct Capture {
    /// Tags this capture's events.
    pub session: u32,
    pub port: Port,
    pub sink: SampleSink,
}

pub enum Cmd {
    Capture(Box<Capture>),
    Stop,
    Quit,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StopReason {
    /// The source disappeared (unplugged) or the link broke.
    Disconnected,
    Error(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Ports(Vec<Port>),
    Started {
        session: u32,
        rate: u32,
    },
    Stopped {
        session: u32,
        reason: StopReason,
    },
    /// PipeWire unreachable or connection lost.
    Fatal(String),
}

#[derive(Clone, Debug)]
pub struct Options {
    pub app_name: String,
    pub app_id: String,
    /// Prefix of our own node names, excluded from the port list.
    pub node_prefix: String,
    /// `node.latency` of the capture stream; `None` leaves it unset.
    pub latency: Option<String>,
    /// Extra stream properties. Empty in the apps; the private test server
    /// (no session manager) needs `adapter.auto-port-config`.
    pub extra: Vec<(String, String)>,
}

pub struct Handle {
    cmd: pw::channel::Sender<Cmd>,
    pub events: mpsc::Receiver<Event>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Handle {
    pub fn send(&self, c: Cmd) {
        let _ = self.cmd.send(c);
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = self.cmd.send(Cmd::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Start the PipeWire thread.
pub fn spawn(opts: Options) -> Handle {
    let (cmd, rx) = pw::channel::channel::<Cmd>();
    let (tx, events) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name(format!("{}-pipewire", opts.node_prefix))
        .spawn(move || {
            if let Err(e) = run(rx, tx.clone(), opts) {
                let _ = tx.send(Event::Fatal(e.to_string()));
            }
        })
        .expect("cannot start the PipeWire thread");
    Handle {
        cmd,
        events,
        thread: Some(thread),
    }
}

#[derive(Default, Clone)]
struct Node {
    name: String,
    class: String,
    description: String,
    app: String,
    channels: Option<u32>,
    positions: Vec<String>,
}

struct Active {
    node_name: String,
    session: u32,
    _stream: pw::stream::StreamRc,
    _listener: pw::stream::StreamListener<Data>,
}

#[derive(Default)]
struct State {
    nodes: BTreeMap<u32, Node>,
    /// Output port global id → (node id, port index in the node, `audio.channel`, monitor).
    ports: BTreeMap<u32, PortInfo>,
    published: Vec<Port>,
    active: Option<Active>,
}

/// (node id, port index in the node, `audio.channel`, is a monitor port)
type PortInfo = (u32, u32, String, bool);

fn is_input(class: &str) -> bool {
    matches!(
        class,
        "Audio/Source" | "Audio/Source/Virtual" | "Audio/Duplex"
    )
}

/// `"[ FL, FR ]"` or `"FL,FR"` → `["FL", "FR"]`.
pub fn parse_positions(s: &str) -> Vec<String> {
    s.trim_matches(|c: char| c == '[' || c == ']' || c.is_whitespace())
        .split([',', ' '])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

/// Ports of every input node, sorted by description then channel.
fn list_ports(
    nodes: &BTreeMap<u32, Node>,
    ports: &BTreeMap<u32, PortInfo>,
    opts: &Options,
) -> Vec<Port> {
    let mut out = vec![];
    for (&id, n) in nodes {
        if !is_input(&n.class)
            || n.name.is_empty()
            || n.name.starts_with(&opts.node_prefix)
            || n.app == opts.app_name
        {
            continue;
        }
        // Positions from the ports (most reliable), then from the node.
        // In port order (`port.id`), not in global id order. Monitor ports
        // only for sources that have no other outputs (null-sink based
        // virtual sources).
        let plain = ports.values().any(|(node, _, _, m)| *node == id && !m);
        let mut own: Vec<(u32, &str)> = ports
            .values()
            .filter(|(node, _, _, m)| *node == id && *m != plain)
            .map(|(_, index, ch, _)| (*index, ch.as_str()))
            .collect();
        own.sort();
        let mut from_ports: Vec<&str> = own.into_iter().map(|(_, ch)| ch).collect();
        from_ports.dedup();
        let positions: Vec<String> = if !from_ports.is_empty() && n.positions.is_empty() {
            from_ports.iter().map(|s| s.to_string()).collect()
        } else if !n.positions.is_empty() {
            n.positions.clone()
        } else if n.channels.is_none() {
            // Ports not announced yet: list the node when they arrive, so a
            // stereo device never shows up briefly as a mono one.
            continue;
        } else {
            let c = n.channels.unwrap_or(1).max(1);
            if c == 1 {
                vec!["MONO".into()]
            } else {
                (0..c).map(|i| format!("AUX{i}")).collect()
            }
        };
        let channels = positions.len() as u32;
        for (i, p) in positions.iter().enumerate() {
            out.push(Port {
                node_name: n.name.clone(),
                description: if n.description.is_empty() {
                    n.name.clone()
                } else {
                    n.description.clone()
                },
                channel: i as u32,
                channels,
                position: p.clone(),
            });
        }
    }
    out.sort_by(|a, b| (&a.description, a.channel).cmp(&(&b.description, b.channel)));
    out
}

fn publish(s: &mut State, tx: &mpsc::Sender<Event>, opts: &Options) {
    let v = list_ports(&s.nodes, &s.ports, opts);
    if v != s.published {
        s.published = v.clone();
        let _ = tx.send(Event::Ports(v));
    }
}

struct Data {
    session: u32,
    format: spa::param::audio::AudioInfoRaw,
    channel: usize,
    sink: SampleSink,
    scratch: Vec<f32>,
    events: mpsc::Sender<Event>,
    failed: bool,
}

impl Data {
    fn fail(&mut self, reason: StopReason) {
        if !self.failed {
            self.failed = true;
            let _ = self.events.send(Event::Stopped {
                session: self.session,
                reason,
            });
        }
    }

    /// Pick one channel of interleaved f32 and hand it to the sink.
    fn samples(&mut self, raw: &[u8]) {
        let ch = self.format.channels().max(1) as usize;
        let pick = self.channel.min(ch - 1);
        let frames = raw.len() / (4 * ch);
        let mut done = 0;
        while done < frames {
            let n = (frames - done).min(self.scratch.len());
            for (k, o) in self.scratch[..n].iter_mut().enumerate() {
                let at = ((done + k) * ch + pick) * 4;
                *o = f32::from_le_bytes([raw[at], raw[at + 1], raw[at + 2], raw[at + 3]]);
            }
            (self.sink)(&self.scratch[..n]);
            done += n;
        }
    }
}

fn format_pod(channels: u32, positions: &[String]) -> Result<Vec<u8>, pw::Error> {
    let mut info = spa::param::audio::AudioInfoRaw::new();
    info.set_format(spa::param::audio::AudioFormat::F32LE);
    // No rate: the graph's own rate, no resampling.
    info.set_channels(channels);
    let mut pos = [0u32; spa::sys::SPA_AUDIO_MAX_CHANNELS as usize];
    for (i, p) in pos.iter_mut().take(channels as usize).enumerate() {
        *p = positions
            .get(i)
            .and_then(|s| position_id(s))
            .unwrap_or(spa::sys::SPA_AUDIO_CHANNEL_AUX0 + i as u32);
    }
    info.set_position(pos);
    let obj = spa::pod::Object {
        type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: spa::param::ParamType::EnumFormat.as_raw(),
        properties: info.into(),
    };
    Ok(spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(obj),
    )
    .map_err(|_| pw::Error::CreationFailed)?
    .0
    .into_inner())
}

fn position_id(s: &str) -> Option<u32> {
    use spa::sys::*;
    Some(match s {
        "MONO" => SPA_AUDIO_CHANNEL_MONO,
        "FL" => SPA_AUDIO_CHANNEL_FL,
        "FR" => SPA_AUDIO_CHANNEL_FR,
        "FC" => SPA_AUDIO_CHANNEL_FC,
        "LFE" => SPA_AUDIO_CHANNEL_LFE,
        "SL" => SPA_AUDIO_CHANNEL_SL,
        "SR" => SPA_AUDIO_CHANNEL_SR,
        "RL" => SPA_AUDIO_CHANNEL_RL,
        "RR" => SPA_AUDIO_CHANNEL_RR,
        _ => SPA_AUDIO_CHANNEL_AUX0 + s.strip_prefix("AUX")?.parse::<u32>().ok()?,
    })
}

fn start(
    core: &pw::core::CoreRc,
    c: Capture,
    node: &Node,
    tx: &mpsc::Sender<Event>,
    opts: &Options,
) -> Result<Active, pw::Error> {
    let port = &c.port;
    let mut props = properties! {
        *pw::keys::MEDIA_TYPE => "Audio",
        *pw::keys::MEDIA_CATEGORY => "Capture",
        *pw::keys::MEDIA_ROLE => "Production",
        *pw::keys::APP_NAME => opts.app_name.clone(),
        *pw::keys::APP_ID => opts.app_id.clone(),
        *pw::keys::NODE_NAME => format!("{}-capture", opts.node_prefix),
        *pw::keys::NODE_DESCRIPTION => opts.app_name.clone(),
        *pw::keys::MEDIA_NAME => format!("{} · {} {}", opts.app_name, port.description, port.position),
        "target.object" => port.node_name.clone(),
        // Stop instead of moving to another source (never the laptop mic).
        "node.dont-reconnect" => "true",
        "node.dont-fallback" => "true",
        "node.dont-move" => "true",
        // Keep the device layout: one channel is picked, never L+R summed.
        "stream.dont-remix" => "true",
    };
    if let Some(l) = &opts.latency {
        props.insert("node.latency", l.clone());
    }
    for (k, v) in &opts.extra {
        props.insert(k.clone(), v.clone());
    }
    let stream = pw::stream::StreamRc::new(core.clone(), &opts.app_name, props)?;
    let data = Data {
        session: c.session,
        format: Default::default(),
        channel: port.channel as usize,
        sink: c.sink,
        scratch: vec![0.0; 8192],
        events: tx.clone(),
        failed: false,
    };
    let listener = stream
        .add_local_listener_with_user_data(data)
        .param_changed(|_, d, id, param| {
            let Some(param) = param else { return };
            if id != spa::param::ParamType::Format.as_raw() || d.format.parse(param).is_err() {
                return;
            }
            let _ = d.events.send(Event::Started {
                session: d.session,
                rate: d.format.rate(),
            });
        })
        .state_changed(|_, d, old, new| match new {
            StreamState::Error(e) => d.fail(StopReason::Error(e)),
            StreamState::Unconnected if old != StreamState::Connecting => {
                d.fail(StopReason::Disconnected)
            }
            _ => {}
        })
        .process(|stream, d| {
            let Some(mut buffer) = stream.dequeue_buffer() else {
                return;
            };
            if d.failed || d.format.channels() == 0 {
                return;
            }
            let Some(data) = buffer.datas_mut().first_mut() else {
                return;
            };
            let (offset, size) = (data.chunk().offset() as usize, data.chunk().size() as usize);
            if let Some(bytes) = data.data()
                && let Some(raw) = bytes.get(offset..offset + size)
            {
                d.samples(raw);
            }
        })
        .register()?;
    let channels = node.positions.len().max(port.channels as usize) as u32;
    let bytes = format_pod(channels, &node.positions)?;
    let mut params = [spa::pod::Pod::from_bytes(&bytes).ok_or(pw::Error::CreationFailed)?];
    stream.connect(
        spa::utils::Direction::Input,
        None,
        pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS,
        &mut params,
    )?;
    Ok(Active {
        node_name: port.node_name.clone(),
        session: c.session,
        _stream: stream,
        _listener: listener,
    })
}

fn run(
    rx: pw::channel::Receiver<Cmd>,
    tx: mpsc::Sender<Event>,
    opts: Options,
) -> Result<(), pw::Error> {
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let core = context.connect_rc(None)?;
    let registry = core.get_registry_rc()?;
    let state = Rc::new(RefCell::new(State::default()));
    let opts = Rc::new(opts);

    let (ml, t) = (mainloop.downgrade(), tx.clone());
    let _core_listener = core
        .add_listener_local()
        .error(move |id, _seq, _res, message| {
            if id == 0 {
                let _ = t.send(Event::Fatal(message.to_string()));
                if let Some(ml) = ml.upgrade() {
                    ml.quit();
                }
            }
        })
        .register();

    let (st, t, o) = (state.clone(), tx.clone(), opts.clone());
    let (st2, t2, o2) = (state.clone(), tx.clone(), opts.clone());
    let _registry_listener = registry
        .add_listener_local()
        .global(move |obj| {
            let Some(props) = obj.props else { return };
            let get = |k: &str| props.get(k).unwrap_or_default().to_string();
            let mut s = st.borrow_mut();
            match obj.type_ {
                ObjectType::Node => {
                    s.nodes.insert(
                        obj.id,
                        Node {
                            name: get("node.name"),
                            class: get("media.class"),
                            description: get("node.description"),
                            app: get("application.name"),
                            channels: props.get("audio.channels").and_then(|c| c.parse().ok()),
                            positions: props
                                .get("audio.position")
                                .map(parse_positions)
                                .unwrap_or_default(),
                        },
                    );
                }
                ObjectType::Port => {
                    if props.get("port.direction") == Some("out")
                        && let Some(node) = props.get("node.id").and_then(|n| n.parse().ok())
                    {
                        let index = props
                            .get("port.id")
                            .and_then(|i| i.parse().ok())
                            .unwrap_or(obj.id);
                        let monitor = props.get("port.monitor") == Some("true");
                        s.ports
                            .insert(obj.id, (node, index, get("audio.channel"), monitor));
                    }
                }
                _ => return,
            }
            publish(&mut s, &t, &o);
        })
        .global_remove(move |id| {
            let mut s = st2.borrow_mut();
            let removed = s.nodes.remove(&id);
            let mut old = None;
            if let Some(n) = &removed
                && s.active.as_ref().is_some_and(|a| a.node_name == n.name)
            {
                old = s.active.take();
                if let Some(a) = &old {
                    let _ = t2.send(Event::Stopped {
                        session: a.session,
                        reason: StopReason::Disconnected,
                    });
                }
            }
            if removed.is_some() || s.ports.remove(&id).is_some() {
                publish(&mut s, &t2, &o2);
            }
            drop(s);
            drop(old);
        })
        .register();

    let (st, t, ml, c, o) = (
        state.clone(),
        tx.clone(),
        mainloop.downgrade(),
        core.clone(),
        opts.clone(),
    );
    let _commands = rx.attach(mainloop.loop_(), move |cmd| match cmd {
        Cmd::Capture(cap) => {
            // The old stream is dropped outside the borrow: its callbacks may run.
            let old = st.borrow_mut().active.take();
            drop(old);
            let session = cap.session;
            let node = {
                let s = st.borrow();
                s.nodes
                    .values()
                    .find(|n| n.name == cap.port.node_name && is_input(&n.class))
                    .cloned()
                    .map(|mut n| {
                        // The layout as listed (ports in order), if the node
                        // itself did not publish one.
                        if n.positions.is_empty() {
                            n.positions = s
                                .published
                                .iter()
                                .filter(|p| p.node_name == n.name)
                                .map(|p| p.position.clone())
                                .collect();
                        }
                        n
                    })
            };
            let Some(node) = node else {
                let _ = t.send(Event::Stopped {
                    session,
                    reason: StopReason::Disconnected,
                });
                return;
            };
            match start(&c, *cap, &node, &t, &o) {
                Ok(a) => st.borrow_mut().active = Some(a),
                Err(e) => {
                    let _ = t.send(Event::Stopped {
                        session,
                        reason: StopReason::Error(e.to_string()),
                    });
                }
            }
        }
        Cmd::Stop => {
            let old = st.borrow_mut().active.take();
            drop(old);
        }
        Cmd::Quit => {
            if let Some(ml) = ml.upgrade() {
                ml.quit()
            }
        }
    });

    mainloop.run();
    let old = state.borrow_mut().active.take();
    drop(old);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> Options {
        Options {
            app_name: "FalcoTuner".into(),
            app_id: "x".into(),
            node_prefix: "falcotuner".into(),
            latency: None,
            extra: vec![],
        }
    }

    #[test]
    fn positions() {
        assert_eq!(parse_positions("[ FL, FR ]"), ["FL", "FR"]);
        assert_eq!(parse_positions("FL,FR"), ["FL", "FR"]);
        assert_eq!(parse_positions("MONO"), ["MONO"]);
        assert!(parse_positions("").is_empty());
        assert_eq!(
            position_id("AUX3"),
            Some(spa::sys::SPA_AUDIO_CHANNEL_AUX0 + 3)
        );
        assert_eq!(position_id("??"), None);
    }

    #[test]
    fn one_port_per_channel_inputs_only() {
        let mut nodes = BTreeMap::new();
        let n = |class: &str, name: &str, pos: &[&str]| Node {
            name: name.into(),
            class: class.into(),
            description: format!("{name} desc"),
            positions: pos.iter().map(|s| s.to_string()).collect(),
            ..Node::default()
        };
        nodes.insert(1, n("Audio/Source", "alsa_input.mtrack", &["FL", "FR"]));
        nodes.insert(2, n("Audio/Sink", "alsa_output.x", &["FL", "FR"]));
        // A source whose ports have not arrived yet is not listed.
        nodes.insert(7, n("Audio/Source", "zz.pending", &[]));
        nodes.insert(3, n("Stream/Output/Audio", "player", &["FL", "FR"]));
        nodes.insert(4, n("Audio/Source", "falcotuner-capture", &["MONO"]));
        let mut mono = n("Audio/Source", "mic", &[]);
        mono.channels = Some(1);
        nodes.insert(5, mono);
        // Node without a published layout: from its ports, in port order.
        nodes.insert(6, n("Audio/Source", "usb.codec", &[]));
        let pmap = BTreeMap::from([
            (90, (6, 1, "FR".to_string(), false)),
            (95, (6, 0, "FL".to_string(), false)),
            // A monitor port next to real outputs is ignored.
            (96, (6, 2, "MON".to_string(), true)),
        ]);
        let ports = list_ports(&nodes, &pmap, &opts());
        let keys: Vec<String> = ports.iter().map(Port::key).collect();
        assert_eq!(
            keys,
            [
                "alsa_input.mtrack#FL",
                "alsa_input.mtrack#FR",
                "mic#MONO",
                "usb.codec#FL",
                "usb.codec#FR"
            ]
        );
        assert_eq!(ports[1].channel, 1);
        assert_eq!(ports[1].channels, 2);
    }

    #[test]
    fn picks_a_single_channel_without_summing() {
        let (tx, _rx) = mpsc::channel();
        let got = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let g = got.clone();
        let mut d = Data {
            session: 0,
            format: Default::default(),
            channel: 1,
            sink: Box::new(move |s| g.lock().unwrap().extend_from_slice(s)),
            scratch: vec![0.0; 3],
            events: tx,
            failed: false,
        };
        d.format.set_channels(2);
        let raw: Vec<u8> = [1.0f32, 10.0, 2.0, 20.0, 3.0, 30.0, 4.0, 40.0, 5.0, 50.0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        d.samples(&raw);
        assert_eq!(*got.lock().unwrap(), [10.0, 20.0, 30.0, 40.0, 50.0]);
    }
}
