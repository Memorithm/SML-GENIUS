//! One frozen study. Only development targets are available to calibration.
//! Keep per-item outputs private. Bind both historical arms to the earlier run.
use super::{
    anchor, load, peak, pinned, read, save, Arm, Bank, Digest, Inference, Path, Result, STEMS,
};
use sml_core::posit::nli::progressive::relations::{Answer, Variant};
use sml_core::tutor::posit_nli::{
    abstention::{Abstention, Calibration},
    relations::Policy,
};
use sml_core::PageId;
use std::collections::BTreeMap;
use std::time::Instant;

pub(super) const BANK: &str = "6688ab5b5e21c209883cb1b9428c9af77717b9396611b9b4199dd374633ddd62";
pub(super) const REL: &str = "5ec8e9372668f4b1eb2fd6154e5c5f47661882618f08f9100846d8f2f8ee5984";
const HISTORY: &str = "b0c6ca6888dbb393fffabc9b359a5ce2de8ae2cf4d5d2dba728182f6d294db28";
const DEV: [&str; 4] = ["dev-sick-en", "dev-sick-fr", "dev-rte3-en", "dev-rte3-fr"];
const MODES: [&str; 4] = ["full", "shadow", "relations", "abstain"];
// Each mode occupies every position once and follows every other mode once.
pub(super) const ORDER: [[usize; 4]; 4] = [[0, 1, 3, 2], [1, 2, 0, 3], [2, 3, 1, 0], [3, 0, 2, 1]];

pub(super) struct Study {
    pub(super) model: Inference,
    pub(super) bank: Bank,
    pub(super) policy: Policy,
    history: String,
}
pub(super) fn labels(stem: &str, n: usize) -> Result<Vec<u8>> {
    let y = pinned(&format!("{stem}.gold"))?
        .lines()
        .map(str::parse::<u8>)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if y.len() != n || y.iter().any(|&v| v > 2) || n == 0 {
        return Err("invalid targets".into());
    }
    Ok(y)
}
impl Study {
    pub(super) fn open(dir: &Path) -> Result<Self> {
        let bank = load(dir, 25000, Digest::from_hex(BANK).unwrap())?;
        let policy = Policy::restore(
            &bank,
            &read("relations.bin", 2 << 20)?,
            Digest::from_hex(REL).unwrap(),
        )?;
        let history = read("history.log", 1 << 20)?;
        if Digest::of(&history).to_hex() != HISTORY {
            return Err("unexpected history".into());
        }
        Ok(Self {
            model: anchor()?,
            bank,
            policy,
            history: String::from_utf8(history)?,
        })
    }

    fn calibrate(&self) -> Result<Abstention> {
        let mut cal = Calibration::default();
        let mut dev = Vec::new();
        for (i, stem) in DEV.into_iter().enumerate() {
            let input = pinned(&format!("{stem}.input"))?;
            let y = labels(stem, input.lines().count())?;
            let mut eligible = 0;
            for (row, gold) in input.lines().zip(&y) {
                let (p, h) = row.split_once('\t').ok_or("development pair")?;
                let d = self.model.predict_abstaining(
                    p,
                    h,
                    &self.bank,
                    &self.policy,
                    Abstention::default(),
                )?;
                eligible += usize::from(d.margin.is_some());
                cal.observe(i % 2, *gold, &d)?;
                dev.push((i % 2, *gold, d.raw.class, d.margin));
            }
            println!("development={stem} n={} eligible={eligible}", y.len());
        }
        let rule = cal.freeze()?;
        for (i, lang) in ["en", "fr"].into_iter().enumerate() {
            let mut n = [0usize; 3];
            let mut changed = [0usize; 3];
            for &(l, gold, class, margin) in &dev {
                if l != i {
                    continue;
                }
                n[gold as usize] += 1;
                if matches!((rule.threshold(),margin),(Some(t),Some(m)) if m<=t)
                    && (gold == 1 || gold == class)
                {
                    changed[gold as usize] += 1;
                }
            }
            if changed[0] * 50 > n[0]
                || changed[2] * 50 > n[2]
                || (rule.threshold().is_some() && changed[1] == 0)
            {
                return Err("unmatched calibration budget".into());
            }
            println!("budget={lang} by_class={n:?} losses_gain_losses={changed:?}");
        }
        // A disabled rule and an enabled zero margin are distinct decisions.
        let bytes = rule.threshold().unwrap_or(u16::MAX).to_le_bytes();
        save("abstention.bin", &bytes)?;
        println!(
            "threshold={:?} seal={} bytes=2",
            rule.threshold(),
            Digest::of(&bytes).to_hex()
        );
        Ok(rule)
    }

    pub(super) fn check(&self, stem: &str, mode: &str, data: &[u8]) -> Result<()> {
        let prefix = format!("predict={mode} panel={stem} ");
        let suffix = format!(" trace={}", Digest::of(data).to_hex());
        if self
            .history
            .lines()
            .filter(|x| x.starts_with(&prefix) && x.ends_with(&suffix))
            .count()
            != 1
        {
            return Err(format!("prior trace mismatch {stem} {mode}").into());
        }
        Ok(())
    }

    fn predict(&self, stem: &str, rule: Abstention, pooled: &mut Timing) -> Result<Digest> {
        let text = pinned(&format!("{stem}.input"))?;
        let new = stem.starts_with("unseen-");
        let mut full = Digest::of(text.as_bytes()).0.to_vec();
        full.extend(Digest::from_hex(BANK).unwrap().0);
        let mut rel = full.clone();
        rel.extend(Digest::from_hex(REL).unwrap().0);
        let mut results = Vec::new();
        let mut times = Timing::default();
        let mut eligible = 0;
        let mut changes = 0;
        for (i, line) in text.lines().enumerate() {
            let (p, h) = line.split_once('\t').ok_or("bad input")?;
            let (mut original, mut shadow, mut raw, mut selective) = (None, None, None, None);
            for mode in ORDER[i % 4] {
                let clock = Instant::now();
                match mode {
                    0 => {
                        original = Some(self.model.predict_progressive(
                            p,
                            h,
                            &self.bank,
                            25000,
                            Arm::Full,
                        )?)
                    }
                    1 => {
                        shadow = Some(self.model.predict_relations(
                            p,
                            h,
                            &self.bank,
                            &self.policy,
                            Variant::Observe,
                        )?)
                    }
                    2 => {
                        raw = Some(self.model.predict_relations(
                            p,
                            h,
                            &self.bank,
                            &self.policy,
                            Variant::Relations,
                        )?)
                    }
                    _ => {
                        selective = Some(self.model.predict_abstaining(
                            p,
                            h,
                            &self.bank,
                            &self.policy,
                            rule,
                        )?)
                    }
                }
                let ns = clock.elapsed().as_nanos() as u64;
                if new {
                    times.0[mode].push(ns);
                }
            }
            let a = original.ok_or("full")?;
            let s = shadow.ok_or("shadow")?;
            let b = raw.ok_or("relations")?;
            let c = selective.ok_or("abstention")?;
            if !same_route(&s, &b)
                || !same_route(&b, &c.raw)
                || a.page != b.page
                || a.units != b.original
                || a.class != s.class
                || s.applied
                || s.switched
                || b.switched
                || c.raw.switched
                || !b.applied
                || !c.raw.applied
                || c.reference != a.class
                || c.raw.class != b.class
            {
                return Err("unmatched route or decision".into());
            }
            let changed = b.class != c.class;
            let allowed = matches!((rule.threshold(),c.margin),(Some(t),Some(m)) if m<=t);
            if changed != allowed
                || (changed && (c.class != 1 || a.class != 1 || b.direct.is_some()))
            {
                return Err("unjustified abstention".into());
            }
            eligible += usize::from(c.margin.is_some());
            changes += usize::from(changed);
            let old = encode(&a.units)?;
            full.extend([a.class, a.page as u8]);
            full.extend(old);
            rel.extend([b.class, b.page as u8, b.direct.unwrap_or(255), 0, 1]);
            rel.extend(old);
            rel.extend(encode(&b.learned)?);
            results.extend([a.class, b.class, c.class]);
        }
        let n = results.len() / 3;
        if new {
            if n != 50000 {
                return Err("test partition size".into());
            }
            times.print(stem);
            for (dest, src) in pooled.0.iter_mut().zip(times.0) {
                dest.extend(src)
            }
        } else {
            self.check(stem, "full", &full)?;
            self.check(stem, "relations", &rel)?;
        }
        save(format!("{stem}.answers"), &results)?;
        let digest = Digest::of(&results);
        println!(
            "frozen={stem} n={n} eligible={eligible} changes={changes} answers={}",
            digest.to_hex()
        );
        Ok(digest)
    }
}
pub(super) fn encode(v: &[PageId]) -> Result<[u8; 8]> {
    if v.len() > 4 || v.iter().any(|x| x.0 >= 25000) {
        return Err("bad route".into());
    }
    let mut ids = [255; 8];
    for (out, id) in ids.chunks_exact_mut(2).zip(v) {
        out.copy_from_slice(&(id.0 as u16).to_le_bytes())
    }
    Ok(ids)
}
pub(super) fn same_route(a: &Answer, b: &Answer) -> bool {
    a.page == b.page && a.original == b.original && a.learned == b.learned && a.direct == b.direct
}
#[derive(Default)]
struct Timing([Vec<u64>; 4]);
impl Timing {
    fn print(&mut self, stem: &str) {
        for (mode, data) in MODES.into_iter().zip(&mut self.0) {
            data.sort_unstable();
            let n = data.len();
            println!(
                "cpu={stem} mode={mode} n={n} p50_ns={} p95_ns={}",
                data[n / 2],
                data[n * 95 / 100]
            );
        }
    }
}

#[derive(Default, Debug)]
pub(super) struct Counts {
    pub(super) n: u64,
    pub(super) correct: [u64; 3],
    pub(super) gains: [u64; 3],
    pub(super) losses: [u64; 3],
    pub(super) missing: u64,
}
impl Counts {
    pub(super) fn add(&mut self, hit: [bool; 3]) {
        self.n += 1;
        for (i, yes) in hit.iter().enumerate() {
            self.correct[i] += u64::from(*yes)
        }
        for (k, (i, j)) in [(0, 1), (1, 2), (0, 2)].into_iter().enumerate() {
            self.gains[k] += u64::from(!hit[i] && hit[j]);
            self.losses[k] += u64::from(hit[i] && !hit[j]);
        }
        self.missing += u64::from((hit[0] || hit[1]) && !hit[2]);
    }
    fn print(&self, id: &str) {
        let [a, b, c] = self.correct;
        let [d, e, f] = self.gains;
        let [g, h, i] = self.losses;
        println!("score={id} n={} full={a} relations={b} abstain={c} gain_ab={d} loss_ab={g} gain_bc={e} loss_bc={h} gain_ac={f} loss_ac={i} lost_union={}",self.n,self.missing);
    }
}
fn report(sealed: &BTreeMap<&str, Digest>) -> Result<()> {
    let groups = pinned("unseen.groups")?;
    let groups = groups.lines().collect::<Vec<_>>();
    if groups.len() != 50000
        || groups
            .iter()
            .any(|g| !matches!(*g, "anli" | "wanli" | "fever"))
    {
        return Err("test groups".into());
    }
    let mut tables = BTreeMap::<String, Counts>::new();
    for (&stem, expected) in sealed {
        let data = read(format!("{stem}.answers"), 1 << 20)?;
        if Digest::of(&data) != *expected || data.len() % 3 != 0 {
            return Err("changed results".into());
        }
        let gold = labels(stem, data.len() / 3)?;
        let new = stem.starts_with("unseen-");
        let hans = stem.starts_with("hans-");
        for (i, (row, y)) in data.chunks_exact(3).zip(gold).enumerate() {
            let hit = std::array::from_fn(|k| {
                if hans {
                    row[k].min(1) == y
                } else {
                    row[k] == y
                }
            });
            let mut add = |id: String| tables.entry(id).or_default().add(hit);
            add(stem.to_string());
            if new {
                let lang = stem.strip_prefix("unseen-").unwrap();
                add("all-new".into());
                add(format!("{stem}-{y}"));
                add(format!("all-new-{y}"));
                add(format!("{}-{lang}", groups[i]));
            } else {
                add("retention".into());
                if hans {
                    add("hans".into())
                }
                if matches!(stem, "diag-cause" | "diag-polarity") {
                    // The pinned industrial file alternates EN/FR premises with three hypotheses each.
                    add(format!("{stem}-{}", ["en", "fr"][i / 3 % 2]));
                }
            }
        }
    }
    for (key, t) in tables {
        t.print(&key)
    }
    Ok(())
}
pub(super) fn run(dir: &Path) -> Result<()> {
    let study = Study::open(dir)?;
    let start = Instant::now();
    let rule = study.calibrate()?;
    println!(
        "calibration_ms={} peak_kib={}",
        start.elapsed().as_millis(),
        peak()
    );
    let mut sealed = BTreeMap::new();
    let mut pooled = Timing::default();
    for stem in ["unseen-en", "unseen-fr"]
        .into_iter()
        .chain(STEMS)
        .chain(["paired"])
    {
        sealed.insert(stem, study.predict(stem, rule, &mut pooled)?);
    }
    pooled.print("all-new");
    println!("prior_traces=34 parity=exact sealed={}", sealed.len());
    report(&sealed)?;
    println!(
        "complete=pass peak_kib={} qualified=0 promotion=none",
        peak()
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn losses_survive_net_gain_and_wrong_to_wrong_changes() {
        let mut x = Counts::default();
        for v in [
            [true, false, true],
            [true, true, false],
            [false, true, true],
            [false, false, false],
        ] {
            x.add(v)
        }
        assert_eq!(x.correct, [2, 2, 2]);
        assert_eq!(x.gains, [1, 1, 1]);
        assert_eq!(x.losses, [1, 1, 1]);
        assert_eq!(x.missing, 1);
    }
    #[test]
    fn balanced_order_and_no_fifth_vote() {
        let mut pairs = [[0; 4]; 4];
        for i in 0..4 {
            let mut p = ORDER[i];
            p.sort_unstable();
            assert_eq!(p, [0, 1, 2, 3]);
            let mut col = ORDER.map(|row| row[i]);
            col.sort_unstable();
            assert_eq!(col, p);
            for w in ORDER[i].windows(2) {
                pairs[w[0]][w[1]] += 1
            }
        }
        for (i, r) in pairs.iter().enumerate() {
            for (j, &v) in r.iter().enumerate() {
                assert_eq!(v, usize::from(i != j))
            }
        }
        assert!(encode(&[PageId(0); 5]).is_err());
    }
}
