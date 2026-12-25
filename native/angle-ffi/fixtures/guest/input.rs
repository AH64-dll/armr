mod elf_jit;
use armr_input::{
    guest::{GuestInput, GuestIo, Value, IMPORTS},
    KeyAction, PointerAction, Viewport,
};
use armr_memory::AddressSpace;
use std::path::Path;
struct Io<'a>(&'a mut AddressSpace);
impl GuestIo for Io<'_> {
    fn executable(&self, pc: u64) -> bool {
        self.0.instruction(pc).is_ok()
    }
    fn write_handle(&mut self, p: u64, h: u64) -> bool {
        self.0.write(p, &h.to_le_bytes()).is_ok()
    }
    fn poll_outputs(
        &mut self,
        fd: Option<(u64, i32)>,
        events: Option<(u64, i32)>,
        data: Option<(u64, u64)>,
    ) -> bool {
        let mut out = Vec::new();
        for (p, v) in [fd, events].into_iter().flatten() {
            out.push((p, v.to_le_bytes().to_vec()));
        }
        if let Some((p, v)) = data {
            out.push((p, v.to_le_bytes().to_vec()));
        }
        if out.iter().enumerate().any(|(i, (p, b))| {
            *p == 0
                || *p % b.len() as u64 != 0
                || p.checked_add(b.len() as u64).is_none()
                || self.0.check_write(*p, b.len()).is_err()
                || out
                    .iter()
                    .take(i)
                    .any(|(q, c)| *p < q + c.len() as u64 && *q < p + b.len() as u64)
        }) {
            return false;
        }
        out.into_iter().all(|(p, b)| self.0.write(p, &b).is_ok())
    }
}
fn main() {
    let path = std::env::args().nth(1).unwrap();
    let mut image = elf_jit::Image::load(Path::new(&path), b"armr_fixture_input", IMPORTS.to_vec());
    let mut input = GuestInput::new(true).unwrap();
    let q = input.queue();
    let v = Viewport::new(4, 4).unwrap();
    for phase in 0..6 {
        match phase {
            0 => {
                input.submit_key(KeyAction::Down(29), 10).unwrap();
                input.submit_key(KeyAction::Down(29), 11).unwrap();
                input
                    .window_mut()
                    .submit_pointer(PointerAction::Down, (1, 1), v, v, 12)
                    .unwrap();
                input.submit_key(KeyAction::Down(42), 13).unwrap();
            }
            1 => input.discard_pending(),
            2 => {
                input
                    .window_mut()
                    .submit_pointer(PointerAction::Down, (1, 1), v, v, 20)
                    .unwrap();
                input.submit_key(KeyAction::Down(42), 21).unwrap();
                input
                    .window_mut()
                    .submit_pointer(PointerAction::Up, (2, 2), v, v, 22)
                    .unwrap();
                input.submit_key(KeyAction::Up(42), 23).unwrap();
            }
            4 => {
                input.submit_key(KeyAction::Down(42), 30).unwrap();
                input.submit_key(KeyAction::Up(42), 31).unwrap();
                assert_eq!(input.begin_callback(7), Ok(None));
            }
            _ => {}
        }
        let start = std::time::Instant::now();
        let result = image.call([q, phase, 0], |name, r, mem| {
            match input
                .dispatch(name, r.x[..5].try_into().unwrap(), &mut Io(mem))
                .unwrap()
            {
                Value::X0(x) => x,
                Value::Void => 0,
                _ => panic!("unexpected float"),
            }
        });
        assert_eq!(result, 1, "phase {phase}");
        if phase == 5 {
            assert!(start.elapsed() >= std::time::Duration::from_millis(1));
        }
    }
    assert_eq!(input.finished().handled, 9);
    assert_eq!(input.finished().unhandled, 0);
    println!("PASS: actual AArch64 NDK key Down/repeat/Cancel-Up and ordered mixed motion+keys; hidden pending presses dropped across focus loss; real logical looper readiness/wake/data and elapsed timeout, explicit zero-sensor policy. Owned synthetic input only.");
}
