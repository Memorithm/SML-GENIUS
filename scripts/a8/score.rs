// Feed the unmodified CCOS search method a projection onto query terms.
// Preserve global N, total length, full document lengths and document TF.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    let mut lines = std::io::stdin().lines();
    while let Some(line) = lines.next() {
        let line = line?;
        let mut header = line.splitn(3, '\t');
        let n: usize = header.next().ok_or("n")?.parse()?;
        let total = header.next().ok_or("length")?.parse()?;
        let q = header.next().ok_or("query")?;
        let mut index = Bm25Index::default();
        index.total_len = total;
        index.ids.resize(n, 0);
        index.doc_len.resize(n, 0);
        let mut ids = BTreeMap::new();
        loop {
            let row = lines.next().ok_or("missing terminator")??;
            if row.is_empty() {
                break;
            }
            let mut cols = row.split_ascii_whitespace();
            let term = cols.next().ok_or("term")?;
            let tid = index.postings.len();
            index.vocab.insert(term.into(), tid);
            let mut list = vec![];
            while let Some(id) = cols.next() {
                let id: u64 = id.parse()?;
                let next = ids.len();
                let j = *ids.entry(id).or_insert(next);
                if j >= n {
                    return Err("too many documents".into());
                }
                index.ids[j] = id;
                index.doc_len[j] = cols.next().ok_or("length")?.parse()?;
                list.push((j, cols.next().ok_or("frequency")?.parse()?));
            }
            index.postings.push(list);
        }
        for h in index.search(q, 16) {
            println!("{} {}", h.id, h.score);
        }
        println!(".");
        std::io::stdout().flush()?;
    }
    Ok(())
}
