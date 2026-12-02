//! Dev tool: best-of-N timing of the pipeline and compositor for each look.
//! cargo run --release --example bench -- [source]

use std::time::Instant;

use phosphor::canvas::Canvas;
use phosphor::media;
use phosphor::pipeline::Pipeline;
use phosphor::presets::LOOKS;
use phosphor::settings::Profile;

fn main() {
    let source = std::env::args().nth(1).unwrap_or_else(|| "builtin:plasma".into());
    let (w, h) = (1920, 1080);
    let mut src = media::open(&source, w as f32 / h as f32, 240).expect("source");
    src.advance(1.0).unwrap();
    for look in LOOKS {
        let mut p = Profile {
            source: source.clone(),
            ..Profile::default()
        };
        (look.apply)(&mut p);
        let p = p.sanitized();
        let mut canvas = Canvas::new(&p, w, h);
        let mut pipe = Pipeline::new(&p, canvas.layout);
        let (mut best_p, mut best_c) = (f64::MAX, f64::MAX);
        for i in 0..60 {
            let t0 = Instant::now();
            pipe.run(src.image(), i as f32 * 0.033, 0.033, true);
            let t1 = Instant::now();
            canvas.compose(&pipe.cells, &p, i as f32 * 0.033);
            let t2 = Instant::now();
            best_p = best_p.min((t1 - t0).as_secs_f64());
            best_c = best_c.min((t2 - t1).as_secs_f64());
        }
        println!(
            "{:<12} pipeline {:5.2} ms   compose {:5.2} ms   => {:4.1}% of a core at 30 fps",
            look.name,
            best_p * 1e3,
            best_c * 1e3,
            (best_p + best_c) * 30.0 * 100.0
        );
    }
}
