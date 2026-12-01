//! Prints the input/output names and shapes of the bundled ONNX models.
//! `cargo run --example inspect_models`
use ort::session::Session;

fn main() -> ort::Result<()> {
    for m in ["models/palm_detection.onnx", "models/hand_landmark.onnx"] {
        let s = Session::builder()?.commit_from_file(m)?;
        println!("{m}");
        for i in s.inputs() {
            println!("  in  {} {:?}", i.name(), i.dtype());
        }
        for o in s.outputs() {
            println!("  out {} {:?}", o.name(), o.dtype());
        }
    }
    Ok(())
}
