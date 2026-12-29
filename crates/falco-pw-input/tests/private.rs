//! Run through `tests/live.sh`: needs its private PipeWire server.
use falco_pw_input::{Capture, Cmd, Event, Handle, Options, Port, spawn};
use falco_tuner_core::{Analyzer, AnalyzerConfig, DetectorConfig, Measure};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn measure(
    h: &Handle,
    analyzer: &Analyzer,
    feed: &Arc<falco_tuner_core::Feed>,
    port: Port,
    session: u32,
    want: f64,
) {
    analyzer.reset();
    let f = feed.clone();
    let t0 = Instant::now();
    h.send(Cmd::Capture(Box::new(Capture {
        session,
        port: port.clone(),
        sink: Box::new(move |s| f.push(s)),
    })));
    let deadline = t0 + Duration::from_secs(8);
    let mut rate = 0;
    let mut good = 0;
    loop {
        while let Ok(e) = h.events.try_recv() {
            match e {
                Event::Started {
                    session: s,
                    rate: r,
                } if s == session => rate = r,
                Event::Stopped { session: s, reason } if s == session => {
                    panic!("stopped: {reason:?}")
                }
                _ => {}
            }
        }
        for fr in analyzer.drain() {
            if let Measure::Pitched { estimate, .. } = fr.measure {
                let cents = 1200.0 * (estimate.hz / want).log2();
                println!("  {:?} {:.3} Hz {cents:+.2}", t0.elapsed(), estimate.hz);
                // Only the chosen line: the other channel is ~15 semitones away.
                if cents.abs() >= 2.0 {
                    good = 0;
                    continue;
                }
                good += 1;
                if good == 10 {
                    println!(
                        "{} {}: {rate} Hz, 10 frames at {:.3} Hz ({cents:+.3} cents), {:?} after the request",
                        port.description,
                        port.position,
                        estimate.hz,
                        t0.elapsed()
                    );
                    return;
                }
            }
        }
        assert!(Instant::now() < deadline, "no pitch from {}", port.key());
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "needs the private server of tests/live.sh"]
fn private_capture_picks_one_channel_and_switches() {
    assert_eq!(
        std::env::var("PIPEWIRE_REMOTE").as_deref(),
        Ok("falcotuner-test"),
        "refusing to run against the session's PipeWire"
    );
    let h = spawn(Options {
        app_name: "FalcoTuner".into(),
        app_id: "test".into(),
        node_prefix: "falcotuner".into(),
        latency: Some("1024/48000".into()),
        // No session manager here: the stream configures its own ports.
        extra: vec![(
            "adapter.auto-port-config".into(),
            "{ mode = dsp position = preserve }".into(),
        )],
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    let ports = loop {
        if let Ok(Event::Ports(p)) = h.events.recv_timeout(Duration::from_millis(200)) {
            let tone: Vec<Port> = p
                .into_iter()
                .filter(|p| p.node_name == "Tone-test")
                .collect();
            if tone.len() == 2 {
                break tone;
            }
        }
        assert!(
            Instant::now() < deadline,
            "Tone-test not listed with two channels"
        );
    };
    println!(
        "ports: {:?}",
        ports.iter().map(Port::key).collect::<Vec<_>>()
    );
    let (analyzer, feed) = Analyzer::spawn(AnalyzerConfig::new(DetectorConfig::guitar(48_000)));
    let feed = Arc::new(feed);
    // Second channel first (G3), then the first (E2): the switch must not
    // carry the previous line's frequency.
    measure(&h, &analyzer, &feed, ports[1].clone(), 1, 196.0);
    measure(&h, &analyzer, &feed, ports[0].clone(), 2, 82.407);
}
