//! Times the two models on CPU and with CoreML, on a synthetic input (macOS only).
//! `cargo run --release --example bench_tracking`
use ort::ep::coreml::{ComputeUnits, CoreML, ModelFormat};
use ort::session::{builder::GraphOptimizationLevel, Session};
use ort::value::TensorRef;
use std::time::Instant;

fn bench(path: &str, n: usize, coreml: Option<ComputeUnits>) -> ort::Result<(f64, f64)> {
    let mut b = Session::builder()?.with_optimization_level(GraphOptimizationLevel::Level3)?.with_intra_threads(4)?;
    if let Some(units) = coreml {
        b = b.with_execution_providers([CoreML::default()
            .with_compute_units(units)
            .with_model_format(ModelFormat::NeuralNetwork)
            .build()
            .error_on_failure()])?;
    }
    let mut s = b.commit_from_file(path)?;
    let input = vec![0.3f32; n * n * 3];
    let mut times = Vec::new();
    for _ in 0..60 {
        let t = Instant::now();
        let x = TensorRef::from_array_view(([1usize, n, n, 3], &input[..]))?;
        let _ = s.run(ort::inputs!["input_1" => x])?;
        times.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    Ok((times[0], times[30]))
}

fn main() -> ort::Result<()> {
    for (label, units) in [
        ("cpu x4", None),
        ("coreml all", Some(ComputeUnits::All)),
        ("coreml cpu+gpu", Some(ComputeUnits::CPUAndGPU)),
        ("coreml cpu+ane", Some(ComputeUnits::CPUAndNeuralEngine)),
    ] {
        let p = bench("models/palm_detection_coreml.onnx", 192, units)?;
        let l = bench("models/hand_landmark.onnx", 224, units)?;
        println!("{label:15} palm min {:.1} / median {:.1} ms, landmarks min {:.1} / median {:.1} ms", p.0, p.1, l.0, l.1);
    }
    Ok(())
}
