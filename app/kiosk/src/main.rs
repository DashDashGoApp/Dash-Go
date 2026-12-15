// dashgo-kiosk CLI (seed): `png <dl.json> <out.png>` renders offline; `show <dl.json> [secs]` presents on $DISPLAY.
use std::time::{Duration, Instant};

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::x11;

mod bench;

fn fonts_dir() -> String {
    // Device layout default: $HOME/dashboard/ui/fonts (the kiosk runs as the device user, whose
    // dashboard checkout lives under their home). Tests and tooling set DASHGO_KIOSK_FONTS.
    std::env::var("DASHGO_KIOSK_FONTS")
        .or_else(|_| std::env::var("HOME").map(|h| format!("{h}/dashboard/ui/fonts")))
        .unwrap_or_else(|_| "ui/fonts".into())
}

fn load(path: &str) -> Scene {
    Scene::from_json(&serde_json::from_slice(&std::fs::read(path).expect("read display list")).expect("parse display list"))
}

fn main() {
    // T6-C5: SIGTERM/SIGINT -> SHUTDOWN_EARLY. The handler only sets a flag; the kiosk loop runs
    // every participant's flush, then the beat, then exits. Installed first so a launcher stop
    // during the boot import cannot land on the default action (which would skip the final beat).
    if let Err(e) = dashgo_kiosk::kiosk::lifecycle::install_signals() { eprintln!("signals: {e}"); }
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("--version") => println!("dashgo-kiosk {}", env!("CARGO_PKG_VERSION")),
        Some("png") => {
            let (dl, out) = (load(&args[2]), &args[3]);
            let mut r = Replay::new(load_faces(&fonts_dir()));
            let t0 = Instant::now();
            r.paint(&dl);
            r.pm.save_png(out).expect("write png");
            println!("wrote {out} in {} ms", t0.elapsed().as_millis());
        }
        Some("show") => {
            let dl = load(&args[2]);
            let secs: u64 = args.get(3).and_then(|a| a.parse().ok()).unwrap_or(15);
            let mut r = Replay::new(load_faces(&fonts_dir()));
            r.paint(&dl);
            let mut x = x11::open_x11(true);
            x11::shm_attach(&mut x);
            x11::xi2_probe(&x);
            let (w, h) = (r.pm.width() as i32, r.pm.height() as i32);
            x11::present(&mut x, &r.pm, 0, 0, w, h);
            x11rb::connection::Connection::flush(&x.conn).unwrap();
            std::thread::sleep(Duration::from_secs(secs));
        }
        Some("bench-e2e") => bench::bench_e2e(&args[2], args.get(3)),
        Some("bench-fade") => bench::bench_fade(&args[2], args.get(3)),
        Some("bench-spin") => bench::bench_spin(&args[2], args.get(3)),
        Some("--input-probe") => input_probe(args.get(2).and_then(|a| a.parse().ok()).unwrap_or(10)),
        Some("data-probe") => data_probe(&args[2..]),
        Some("--scene-name") => std::process::exit(status_cmd(&args[1..])),
        Some("evmap-probe") => evmap_probe(&args[2..]),
        Some("run") => run_kiosk(&args[2..]),
        Some("shots") => run_shots(&args[2..]),
        _ => eprintln!("usage: dashgo-kiosk --version | png <dl.json> <out.png> | show <dl.json> [secs] | --scene-name splash|safe-mode [--png FILE] [--vp WxH] [--seconds S] | run [--port N] [--scene FILE] [--scene-name splash|safe-mode] [--seconds S] | --input-probe [secs] | data-probe --port <n> | evmap-probe --scene FILE --styles FILE [--port N] | bench-e2e <fixtures-dir> [iters] | bench-fade <fixtures-dir> [iters] | bench-spin <fixtures-dir> [runs]"),
    }
}

/// S5b: the kiosk loop on $DISPLAY. The scene is the LIVE dashboard built by the S3 builder
/// (rebuilt on every data arrival); `--scene FILE` overrides it with a captured display list.
/// `--seconds` bounds the run (tests), `--port` turns on the S1 data client on its refresh
/// timers. Prints the run summary at exit.
fn run_kiosk(args: &[String]) {
    use dashgo_kiosk::kiosk::{RunOpts, xhost};
    // T6-C4: one-shot localStorage → state-dir migration on first native boot (never fatal,
    // a no-op once `.t6-imported` exists).
    dashgo_kiosk::kiosk::import::import_at_boot();
    // T7: `--scene-name` selects a native status page instead of the dashboard loop; both it and
    // the captured `--scene FILE` override exist, so asking for both is a usage error, not a
    // silent precedence rule.
    if args.iter().any(|a| a == "--scene-name") {
        if args.iter().any(|a| a == "--scene") {
            eprintln!("dashgo-kiosk run: --scene FILE and --scene-name NAME are mutually exclusive");
            std::process::exit(2);
        }
        std::process::exit(status_cmd(args));
    }
    let mut opts = RunOpts { port: None, seconds: None, scene: None, png: None, messages: None };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--port" => opts.port = it.next().and_then(|p| p.parse().ok()),
            "--seconds" => opts.seconds = it.next().and_then(|s| s.parse::<f64>().ok()).map(|s| (s * 1000.0) as u64),
            "--scene" => opts.scene = it.next().cloned(),
            "--png" => opts.png = it.next().cloned(),
            other => { eprintln!("dashgo-kiosk run: unknown flag {other}"); std::process::exit(2); }
        }
    }
    let sum = xhost::run_x(&opts);
    print!("{}", sum.report());
    // FX28: a panic storm is a broken binary, not a bad frame — leave non-zero so the launcher
    // counts a strike (`app/kiosk.sh`: a non-0/143 rc is a `crash`) instead of looping forever.
    if sum.panic_limit { std::process::exit(3); }
}

/// Headless evidence run (F2b): the SAME loop and builder as `run`, no X server. Dumps the
/// presented pixmap to PNG every `--every` ms so clock ticks can be compared as pixels.
fn run_shots(args: &[String]) {
    use dashgo_kiosk::kiosk::{RunOpts, offscreen};
    let mut opts = RunOpts { port: None, seconds: None, scene: None, png: None, messages: None };
    let (mut vp, mut out, mut every) = ((1024u32, 600u32), ".".to_string(), 1000u64);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--port" => opts.port = it.next().and_then(|p| p.parse().ok()),
            "--seconds" => opts.seconds = it.next().and_then(|s| s.parse::<f64>().ok()).map(|s| (s * 1000.0) as u64),
            "--scene" => opts.scene = it.next().cloned(),
            "--png" => opts.png = it.next().cloned(),
            "--messages" => opts.messages = it.next().cloned(),
            "--out" => out = it.next().cloned().unwrap_or(out),
            "--every" => every = it.next().and_then(|v| v.parse().ok()).unwrap_or(every),
            "--vp" => {
                if let Some((w, h)) = it.next().and_then(|v| v.split_once('x')) {
                    vp = (w.parse().unwrap_or(vp.0), h.parse().unwrap_or(vp.1));
                }
            }
            other => { eprintln!("dashgo-kiosk shots: unknown flag {other}"); std::process::exit(2); }
        }
    }
    let sum = offscreen::run_shots(&opts, vp, &out, every);
    print!("{}", sum.report());
}

/// FX24: the event map's device measurement harness — the REAL frame loop, headless, against this
/// box's own control server, driven by a synthetic day-cell/card press (`kiosk::evmap_probe`).
/// Prints no panel content: only `EVMAPPROF`/`EVMAPPROBE` timing lines.
fn evmap_probe(args: &[String]) {
    use dashgo_kiosk::kiosk::evmap_probe::{self, Opts};
    let mut o = Opts { port: 8090, scene: String::new(), styles: String::new(), location: None, runs: 2, seconds: 4000 };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--port" => o.port = it.next().and_then(|v| v.parse().ok()).unwrap_or(o.port),
            "--scene" => o.scene = it.next().cloned().unwrap_or_default(),
            "--styles" => o.styles = it.next().cloned().unwrap_or_default(),
            "--location" => o.location = it.next().cloned(),
            "--runs" => o.runs = it.next().and_then(|v| v.parse().ok()).unwrap_or(o.runs),
            "--seconds" => o.seconds = it.next().and_then(|v| v.parse::<f64>().ok()).map(|s| (s * 1000.0) as u64).unwrap_or(o.seconds),
            other => {
                eprintln!("dashgo-kiosk evmap-probe: unknown flag {other}");
                std::process::exit(2);
            }
        }
    }
    if o.scene.is_empty() || o.styles.is_empty() {
        eprintln!("usage: dashgo-kiosk evmap-probe --port N --scene <capture.json> --styles <styles.json> [--location Q] [--runs N] [--seconds S]");
        std::process::exit(2);
    }
    std::process::exit(evmap_probe::probe(&o));
}

/// S1: load every main-dashboard source from the local control server and print one
/// `name<TAB>state<TAB>detail` line per source. Exit 0 even with source errors (non-fatal by
/// design, like the web UI); errors also print as `name ERR detail` lines after the summary.
fn data_probe(args: &[String]) {
    let mut port: Option<u16> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--port" {
            port = it.next().and_then(|p| p.parse().ok());
        }
    }
    let Some(port) = port else {
        eprintln!("usage: dashgo-kiosk data-probe --port <n>");
        std::process::exit(2);
    };
    let d = dashgo_kiosk::data::load_dashboard(port);
    for line in dashgo_kiosk::data::summary_lines(&d) {
        println!("{line}");
    }
}

/// T4 D4: map a fullscreen probe window, print the device registry, then one line
/// per `InputEvent` for `secs` seconds. Non-blocking pump polled every 5 ms; no
/// threads (see `input::device` module docs). Takes keyboard focus on purpose.
fn input_probe(secs: u64) {
    use dashgo_kiosk::input::device::InputSource;
    let x = x11::open_x11(true);
    let mut src = InputSource::new(&x);
    for d in src.registry().devices.iter() {
        let role = if d.master { "master".to_string() } else { format!("slave→{}", d.attachment) };
        println!("device\tid={}\t{}\t{}\ttouch={}", d.id, d.name, role, d.touch);
    }
    println!("touch_masters={}", src.registry().touch_masters().count());
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(secs) {
        for (did, sid, ev) in src.drain(&x) {
            println!("{}\tdev={} src={}", ev.probe_line(), src.device_name(did), src.device_name(sid));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("probe done events_ok touch_seq_errors={}", src.touch_seq_errors);
}

/// T7 (plan D13): `--scene-name splash|safe-mode` — the launcher's boot splash and recovery page,
/// painted natively instead of by `surf`. `--png FILE` writes the frame headlessly (no `$DISPLAY`);
/// otherwise the page is presented fullscreen and blocks until the launcher kills it (`--seconds`
/// bounds it for evidence runs). `--scene FILE` (the captured display list) is untouched.
fn status_cmd(args: &[String]) -> i32 {
    use dashgo_kiosk::kiosk::status;
    let mut o = status::Opts::default();
    let mut name: Option<status::Name> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--scene-name" => match it.next().map(String::as_str) {
                Some(v) => match status::parse(v) {
                    Ok(n) => name = Some(n),
                    Err(e) => { eprintln!("{e}"); return 2; }
                },
                None => {
                    eprintln!("dashgo-kiosk: --scene-name needs a value; accepted values: {}", status::NAMES.join(", "));
                    return 2;
                }
            },
            "--png" => o.png = it.next().cloned(),
            "--seconds" => o.seconds = it.next().and_then(|s| s.parse::<f64>().ok()),
            "--vp" => {
                if let Some((w, h)) = it.next().and_then(|v| v.split_once('x')) {
                    o.vp = Some((w.parse().unwrap_or(1024), h.parse().unwrap_or(600)));
                }
            }
            "--version" => o.version = it.next().cloned().unwrap_or_default(),
            "--reason" => o.error = it.next().cloned().unwrap_or_default(),
            "--retry-in" => o.retry_in = it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            "--host" => o.host = it.next().cloned().unwrap_or_else(|| o.host.clone()),
            // Accepted and ignored so a `run`-shaped command line keeps parsing: a status page has
            // no data client.
            "--port" => { it.next(); }
            other => {
                eprintln!("dashgo-kiosk: unknown flag {other} for --scene-name");
                return 2;
            }
        }
    }
    let Some(name) = name else {
        eprintln!("dashgo-kiosk: --scene-name needs a value; accepted values: {}", status::NAMES.join(", "));
        return 2;
    };
    o.name = name;
    status::run(&o)
}
