//! Safe Rust transport for a single qualified, supervised resident CUDA worker.
use std::io::{self, Read, Write};

const MAX_PAGES: u32 = 48_829;
const MAX_EVENTS: usize = 65_536;
const INIT: u32 = 1;
const APPLY: u32 = 2;
const EXPORT: u32 = 3;
const STOP: u32 = 4;
const EVENT_BYTES: usize = 6;
const SPAN_BYTES: usize = 12;

#[derive(Clone, Copy, Eq, PartialEq)]
enum State {
    New,
    Ready(u32),
    Poisoned,
    Stopped,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ApplyResult {
    pub gpu_ns: u64,
    pub wall_ns: u64,
    pub losses: Vec<f64>,
    pub counters: Vec<[u32; 3]>,
}

pub struct CudaPipe<R, W> {
    read: R,
    write: W,
    state: State,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn geometry(pages: u32) -> io::Result<(usize, usize)> {
    if !(1..=MAX_PAGES).contains(&pages) {
        return Err(invalid("CUDA atlas page count"));
    }
    Ok((pages as usize * 4096, pages as usize * 128))
}

impl<R: Read, W: Write> CudaPipe<R, W> {
    /// Pipes must belong to the exact admitted worker under a time-bounded supervisor.
    pub fn from_pipes(read: R, write: W) -> Self {
        Self {
            read,
            write,
            state: State::New,
        }
    }

    fn send(&mut self, opcode: u32, len: usize) -> io::Result<()> {
        self.write.write_all(b"SCT1")?;
        self.write.write_all(&opcode.to_le_bytes())?;
        self.write.write_all(
            &u32::try_from(len)
                .map_err(|_| invalid("CUDA frame size"))?
                .to_le_bytes(),
        )
    }

    fn read_n<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut v = [0; N];
        self.read.read_exact(&mut v)?;
        Ok(v)
    }

    fn expect(&mut self, opcode: u32, len: usize) -> io::Result<()> {
        self.write.flush()?;
        if self.read_n::<4>()? != *b"SCT1" {
            return Err(invalid("CUDA frame magic"));
        }
        let op = u32::from_le_bytes(self.read_n()?);
        let size = u32::from_le_bytes(self.read_n()?) as usize;
        if op == 0 && size == 12 {
            let domain = u32::from_le_bytes(self.read_n()?);
            let stage = u32::from_le_bytes(self.read_n()?);
            let code = u32::from_le_bytes(self.read_n()?);
            return Err(io::Error::other(format!(
                "CUDA worker failed: domain={domain} stage={stage} code={code}"
            )));
        }
        if op != opcode || size != len {
            return Err(invalid("CUDA response opcode or length"));
        }
        Ok(())
    }

    pub fn init(&mut self, pages: u32, master_le: &[u8], bitmap: &[u8]) -> io::Result<()> {
        if self.state != State::New {
            return Err(invalid("CUDA worker already initialized or poisoned"));
        }
        let (m, b) = geometry(pages)?;
        if master_le.len() != m || bitmap.len() != b {
            return Err(invalid("CUDA init buffer lengths"));
        }
        self.state = State::Poisoned;
        self.send(INIT, 4 + m + b)?;
        self.write.write_all(&pages.to_le_bytes())?;
        self.write.write_all(master_le)?;
        self.write.write_all(bitmap)?;
        self.expect(INIT, 0)?;
        self.state = State::Ready(pages);
        Ok(())
    }

    pub fn apply(&mut self, eta: f32, events: &[u8], spans: &[u8]) -> io::Result<ApplyResult> {
        let State::Ready(pages) = self.state else {
            return Err(invalid("CUDA worker not ready"));
        };
        let n = events.len() / EVENT_BYTES;
        let s = spans.len() / SPAN_BYTES;
        if n == 0
            || n > MAX_EVENTS
            || s == 0
            || s > pages as usize
            || s > n
            || events.len() != n * EVENT_BYTES
            || spans.len() != s * SPAN_BYTES
            || !(eta > 0.0 && eta <= 1.0)
        {
            return Err(invalid("CUDA input tape bounds"));
        }
        self.state = State::Poisoned;
        self.send(APPLY, 12 + events.len() + spans.len())?;
        self.write.write_all(&eta.to_le_bytes())?;
        self.write.write_all(&(n as u32).to_le_bytes())?;
        self.write.write_all(&(s as u32).to_le_bytes())?;
        self.write.write_all(events)?;
        self.write.write_all(spans)?;
        self.expect(APPLY, 16 + 8 * n + 12 * s)?;
        let gpu_ns = u64::from_le_bytes(self.read_n()?);
        let wall_ns = u64::from_le_bytes(self.read_n()?);
        let mut losses = Vec::with_capacity(n);
        for _ in 0..n {
            let v = f64::from_le_bytes(self.read_n()?);
            if !v.is_finite() || v < 0.0 {
                return Err(invalid("CUDA loss out of range"));
            }
            losses.push(v);
        }
        let mut counters = Vec::with_capacity(s);
        let mut counted = 0usize;
        for _ in 0..s {
            let events = u32::from_le_bytes(self.read_n()?);
            let writes = u32::from_le_bytes(self.read_n()?);
            let touches = u32::from_le_bytes(self.read_n()?);
            if events == 0
                || events as usize > n
                || writes != 17 * events
                || touches > writes
                || touches > 1024
            {
                return Err(invalid("CUDA counters out of range"));
            }
            counted += events as usize;
            counters.push([events, writes, touches]);
        }
        if counted != n {
            return Err(invalid("CUDA event count differs"));
        }
        self.state = State::Ready(pages);
        Ok(ApplyResult {
            gpu_ns,
            wall_ns,
            losses,
            counters,
        })
    }

    /// The caller must commit the checkpoint only after this returns success;
    /// buffers can be partial on a transport error and must then be discarded.
    pub fn export(&mut self, master_le: &mut [u8], bitmap: &mut [u8]) -> io::Result<()> {
        let State::Ready(pages) = self.state else {
            return Err(invalid("CUDA worker not ready"));
        };
        let (m, b) = geometry(pages)?;
        if master_le.len() != m || bitmap.len() != b {
            return Err(invalid("CUDA export buffer lengths"));
        }
        self.state = State::Poisoned;
        self.send(EXPORT, 0)?;
        self.expect(EXPORT, 4 + m + b)?;
        if u32::from_le_bytes(self.read_n()?) != pages {
            return Err(invalid("CUDA checkpoint geometry differs"));
        }
        self.read.read_exact(master_le)?;
        self.read.read_exact(bitmap)?;
        self.state = State::Ready(pages);
        Ok(())
    }

    pub fn stop(&mut self) -> io::Result<()> {
        if !matches!(self.state, State::Ready(_)) {
            return Err(invalid("CUDA worker not ready"));
        }
        self.state = State::Poisoned;
        self.send(STOP, 0)?;
        self.expect(STOP, 0)?;
        self.state = State::Stopped;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn frame(op: u32, payload: &[u8]) -> Vec<u8> {
        [
            b"SCT1".as_slice(),
            &op.to_le_bytes(),
            &(payload.len() as u32).to_le_bytes(),
            payload,
        ]
        .concat()
    }
    #[test]
    fn resident_sequence_keeps_losses_and_checkpoints_exact() {
        let mut result = Vec::new();
        result.extend(20u64.to_le_bytes());
        result.extend(100u64.to_le_bytes());
        result.extend(1.0f64.to_le_bytes());
        result.extend(1u32.to_le_bytes());
        result.extend(17u32.to_le_bytes());
        result.extend(4u32.to_le_bytes());
        let checkpoint = [1u32.to_le_bytes().as_slice(), &[5u8; 4096], &[7u8; 128]].concat();
        let reply = [
            frame(INIT, &[]),
            frame(APPLY, &result),
            frame(EXPORT, &checkpoint),
            frame(STOP, &[]),
        ]
        .concat();
        let mut c = CudaPipe::from_pipes(Cursor::new(reply), Vec::new());
        c.init(1, &[0; 4096], &[0; 128]).unwrap();
        assert_eq!(
            c.apply(0.15, &[0; 6], &[0; 12]).unwrap().counters,
            vec![[1, 17, 4]]
        );
        let mut m = [0; 4096];
        let mut b = [0; 128];
        c.export(&mut m, &mut b).unwrap();
        assert_eq!(m, [5; 4096]);
        assert_eq!(b, [7; 128]);
        c.stop().unwrap();
        assert!(c.apply(0.15, &[0; 6], &[0; 12]).is_err());
    }
    #[test]
    fn runtime_error_and_invalid_frame_poison_no_followup_messages() {
        for failure in [
            frame(0, &[2, 0, 0, 0, 17, 0, 0, 0, 94, 0, 0, 0]),
            frame(APPLY, b"bad"),
        ] {
            let mut c = CudaPipe::from_pipes(
                Cursor::new([frame(INIT, &[]), failure].concat()),
                Vec::new(),
            );
            c.init(1, &[0; 4096], &[0; 128]).unwrap();
            assert!(c.apply(0.15, &[0; 6], &[0; 12]).is_err());
            let sent = c.write.len();
            assert!(c.export(&mut [0; 4096], &mut [0; 128]).is_err());
            assert!(c.stop().is_err());
            assert_eq!(c.write.len(), sent);
        }
    }
}
