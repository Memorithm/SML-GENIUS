impl Pointer {
    pub fn save(&self, p: &Path) -> io::Result<()> {
        let mut w = std::io::BufWriter::new(std::fs::File::create_new(p)?);
        w.write_all(b"SML11P01")?;
        for f in &self.weights {
            w.write_all(&f.to_le_bytes())?
        }
        w.flush()
    }
    pub fn update(
        &mut self,
        q: &str,
        text: &str,
        answer: &str,
        step: u32,
        sums: &mut [f64],
    ) -> bool {
        let s = Sample::new(q, text);
        let a = lex(answer);
        if a.is_empty() || a.len() > MAX_SPAN {
            return false;
        }
        let mut found = s
            .tokens
            .windows(a.len())
            .enumerate()
            .filter(|(_, ws)| ws.iter().zip(&a).all(|(x, y)| x.key == y.key));
        let Some((i, _)) = found.next() else {
            return false;
        };
        if found.next().is_some() {
            return false;
        }
        let j = i + a.len() - 1;
        let (p, r, _) = s.best(self).unwrap();
        if (p, r) != (i, j) {
            let mut bump = |k: usize, n: f32| {
                self.weights[k] += n;
                sums[k] += f64::from(n) * f64::from(step)
            };
            for (l, u, n) in [(i, j, 1.), (p, r, -1.)] {
                for &key in &s.features[l] {
                    bump(key, n)
                }
                for &key in &s.features[u] {
                    bump(key + BINS, n)
                }
                for k in s.joint(l, u) {
                    bump(k + 2 * BINS, n)
                }
            }
        }
        true
    }
}
