// Append-only explicit facts. The parent A8 store owns the session lock.
use super::*;
type Facts = BTreeMap<String, BTreeMap<String, BTreeSet<String>>>;
pub(super) struct History {
    pub(super) entries: Facts,
    log: File,
}
const UNKNOWN: &str = "Je ne sais pas.";
pub(super) fn date(s: &str) -> bool {
    if s.len() != 10
        || !s.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
    {
        return false;
    }
    let y = s[..4].parse::<u32>().unwrap();
    let m = s[5..7].parse::<usize>().unwrap();
    let d = s[8..].parse::<u32>().unwrap();
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    y > 0
        && (1..=12).contains(&m)
        && d >= 1
        && d <= [
            31,
            28 + u32::from(leap),
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
            31,
        ][m - 1]
}
fn parse(s: &str) -> Result<(String, String, String)> {
    let (when, rest) = s.split_once(' ').ok_or("expected YYYY-MM-DD key = value")?;
    let (k, v) = rest.split_once('=').ok_or("missing value")?;
    let key = k.trim().to_lowercase();
    let value = v.trim();
    if !valid_line(s)
        || !date(when)
        || key.is_empty()
        || key.contains('|')
        || key.len() > 128
        || value.is_empty()
        || value.len() > 1024
    {
        return Err("invalid dated fact".into());
    }
    Ok((key, when.to_owned(), value.to_owned()))
}
impl History {
    pub(super) fn open(dir: &Path) -> Result<Self> {
        let path = dir.join("facts.a10");
        if path.is_symlink() {
            return Err("unexpected symlink".into());
        }
        let log = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(path)?;
        if log.metadata()?.len() > 8_388_608 {
            return Err("fact quota".into());
        }
        let mut entries = Facts::new();
        let mut input = BufReader::new(&log);
        loop {
            let mut row = String::new();
            if input.read_line(&mut row)? == 0 {
                break;
            }
            let (hash, s) = row
                .strip_suffix('\n')
                .ok_or("partial fact")?
                .split_once('\t')
                .ok_or("fact format")?;
            if Digest::of(s.as_bytes()).to_hex() != hash {
                return Err("damaged fact".into());
            }
            let (k, t, v) = parse(s)?;
            entries
                .entry(k)
                .or_default()
                .entry(t)
                .or_default()
                .insert(v);
        }
        Ok(Self { log, entries })
    }
    fn learn(&mut self, s: &str) -> Result<String> {
        let (k, t, v) = parse(s)?;
        let old = self.entries.get(&k).and_then(|dates| dates.get(&t));
        if old.is_some_and(|values| values.contains(&v)) {
            return Ok("UNCHANGED".into());
        }
        let rec = format!("{}\t{s}\n", Digest::of(s.as_bytes()).to_hex());
        if self.log.metadata()?.len() + rec.len() as u64 > 8_388_608 {
            return Err("fact quota".into());
        }
        self.log.write_all(rec.as_bytes())?;
        self.log.sync_data()?;
        let set = self.entries.entry(k).or_default().entry(t).or_default();
        set.insert(v);
        Ok(if set.len() == 1 {
            "LEARNED"
        } else {
            "CONFLICT"
        }
        .to_owned())
    }
    fn recall(&self, keys: &str, until: &str) -> String {
        let mut answers = vec![];
        for item in keys.split('|').take(8) {
            let k = item.trim().to_lowercase();
            let Some((date, set)) = self
                .entries
                .get(&k)
                .and_then(|dates| dates.range(..=until.to_owned()).next_back())
            else {
                answers.push(format!("{k} = {UNKNOWN}"));
                continue;
            };
            let v = if set.len() == 1 {
                set.first().unwrap().as_str()
            } else {
                "conflit non résolu"
            };
            answers.push(format!("{k} = {v} [{date}]"));
        }
        answers.join(" • ")
    }
    pub(super) fn command(&mut self, q: &str) -> Result<Option<String>> {
        if let Some(s) = q.strip_prefix("/learn ") {
            return self.learn(s).map(Some);
        }
        if let Some(s) = q.strip_prefix("/asof ") {
            let (t, k) = s.split_once(' ').ok_or("expected date and key")?;
            if !date(t) {
                return Err("invalid date".into());
            }
            return Ok(Some(self.recall(k, t)));
        }
        if let Some(s) = q.strip_prefix("/recall ") {
            return Ok(Some(self.recall(s, "9999-12-31")));
        }
        if let Some(s) = q.strip_suffix('?') {
            let key = s.trim().to_lowercase();
            if self.entries.contains_key(&key) {
                return Ok(Some(self.recall(&key, "9999-12-31")));
            }
        }
        Ok(None)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar() {
        assert!(date("2024-02-29"));
        for s in [
            "1900-02-29",
            "2025-02-29",
            "2026-04-31",
            "2024-00-01",
            "二〇二六",
        ] {
            assert!(!date(s))
        }
    }
    #[test]
    fn preservation() -> Result<()> {
        let path = std::env::temp_dir().join(format!(
            "sml10-history-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&path)?;
        let mut h = History::open(&path)?;
        h.learn("2024-10-01 Ville = Lille")?;
        h.learn("2026-03-20 ville = Lyon")?;
        h.learn("2023-02-10 couleur = bleu")?;
        assert_eq!(h.learn("2023-02-10 couleur = bleu")?, "UNCHANGED");
        assert_eq!(h.learn("2026-03-20 ville = Nice")?, "CONFLICT");
        drop(h);
        let mut h = History::open(&path)?;
        assert_eq!(
            h.command("/asof 2025-01-01 VILLE")?.unwrap(),
            "ville = Lille [2024-10-01]"
        );
        assert_eq!(
            h.command("/recall ville | couleur")?.unwrap(),
            "ville = conflit non résolu [2026-03-20] • couleur = bleu [2023-02-10]"
        );
        assert!(h.learn("2026-02-31 ville = X").is_err());
        h.learn("2026-05-01 ville = Caen")?;
        assert_eq!(h.command("Ville ?")?.unwrap(), "ville = Caen [2026-05-01]");
        h.log.write_all(b"broken")?;
        drop(h);
        assert!(History::open(&path).is_err());
        fs::remove_dir_all(path)?;
        Ok(())
    }
}
