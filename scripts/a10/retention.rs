// Compare normalized byte probabilities, holding out all DEV articles.
// Exit 2 if a DEV block regresses. The files are never mutated.
use std::{
    env, fs,
    io::{BufReader, ErrorKind, Read},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
struct Cost {
    data: Vec<u8>,
    norm: Vec<f64>,
}
impl Cost {
    fn load(name: &str) -> Result<Self> {
        let data = fs::read(name)?;
        if data.len() != 40 + (1 << 25) || &data[..8] != b"SML10V01" {
            return Err("bank".into());
        }
        let norm = data[40..40 + (1 << 24)]
            .chunks_exact(256)
            .map(|row| {
                row.iter()
                    .map(|&v| (-f64::from(v) / 8.).exp2())
                    .sum::<f64>()
                    .log2()
            })
            .collect();
        Ok(Self { data, norm })
    }
    fn loss(&self, b: &[u8]) -> f64 {
        b.windows(3)
            .map(|t| {
                let row = usize::from(t[0]) * 256 + usize::from(t[1]);
                f64::from(self.data[40 + row * 256 + usize::from(t[2])]) / 8. + self.norm[row]
            })
            .sum()
    }
}
fn main() -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args.len() < 3 {
        return Err("before.bin after.bin dev...".into());
    }
    let a = Cost::load(&args[0])?;
    let b = Cost::load(&args[1])?;
    let mut regressed = false;
    println!("block\tdocs\tbytes\tbefore_bits\tafter_bits\tbetter\tworse");
    for file in &args[2..] {
        let mut f = BufReader::new(fs::File::open(file)?);
        let (mut docs, mut bytes, mut old, mut new, mut wins, mut losses) =
            (0u64, 0u64, 0., 0., 0u64, 0u64);
        loop {
            let mut buf = [0; 4];
            match f.read_exact(&mut buf[..1]) {
                Ok(()) => (),
                Err(e) if e.kind() == ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(e.into()),
            };
            f.read_exact(&mut buf[1..])?;
            let n = u32::from_le_bytes(buf) as usize;
            if !(3..=4_194_304).contains(&n) {
                return Err("length".into());
            }
            let mut v = vec![0; n];
            f.read_exact(&mut v)?;
            let l = a.loss(&v);
            let r = b.loss(&v);
            docs += 1;
            bytes += (n - 2) as u64;
            old += l;
            new += r;
            wins += u64::from(r < l);
            losses += u64::from(r > l);
        }
        if docs == 0 {
            return Err("empty block".into());
        }
        regressed |= new > old;
        println!("{file}\t{docs}\t{bytes}\t{old:.6}\t{new:.6}\t{wins}\t{losses}");
    }
    if regressed {
        std::process::exit(2)
    }
    Ok(())
}
