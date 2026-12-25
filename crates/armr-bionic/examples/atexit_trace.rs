// Synthetic host trace for the frozen C++ finalizer differential; no guest execution.
use armr_bionic::atexit::{Finalizer, Finalizers};
use std::io::{self, Read};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = String::new();
    io::stdin().take(64 * 1024).read_to_string(&mut input)?;
    let mut finalizers = Finalizers::new(3);
    let mut front = None;
    for line in input.lines() {
        let mut words = line.split_whitespace();
        match words.next() {
            None => continue,
            Some("r") => {
                let mut word = || {
                    words
                        .next()
                        .ok_or("missing number")?
                        .parse::<u64>()
                        .map_err(|_| "invalid number")
                };
                let f = Finalizer {
                    function: word()?,
                    argument: word()?,
                    dso: word()?,
                };
                println!("r {}", if finalizers.register(f) { 0 } else { u64::MAX });
            }
            Some("n") => {
                front = finalizers.next_pending();
                if let Some(f) = front {
                    println!("n {} {} {}", f.function, f.argument, f.dso);
                } else {
                    println!("n -");
                }
            }
            Some("c") => {
                println!(
                    "c {}",
                    u8::from(front.take().is_some_and(|v| finalizers.complete(v)))
                );
            }
            Some("d") => {
                front = None;
                println!("d {}", finalizers.discard_for_process_exit());
            }
            _ => return Err("unknown operation".into()),
        }
    }
    Ok(())
}
