fn main() -> std::io::Result<()> {
    let mut index = Bm25Index::default();
    let mut lines = std::io::stdin().lines();
    let query = lines.next().expect("query")?;
    for (i, line) in lines.enumerate() {
        index.add(i as u64, &line?);
    }
    for hit in index.search(&query, 16) {
        println!("{} {}", hit.id, hit.score);
    }
    Ok(())
}
