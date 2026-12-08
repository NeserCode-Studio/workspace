use super::*;

pub(in crate::storage) fn audit(
    store: &Store,
    connection: &Connection,
    report: &mut IntegrityReport,
) -> Result<()> {
    let mut generations = connection.prepare("SELECT id,config FROM rag_generations")?;
    let allow_cloud = connection.query_row("SELECT allow_cloud FROM project", [], |r| r.get(0))?;
    for row in
        generations.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
    {
        let (id, config) = row?;
        if serde_json::from_str::<ModelConfig>(&config)
            .ok()
            .is_none_or(|config| config.validate(allow_cloud).is_err())
        {
            report.corrupt.push(format!("rag-config:{id}"));
        }
    }
    let mut pointers=connection.prepare("SELECT value FROM (SELECT desired_generation AS value FROM rag_settings UNION ALL SELECT active_generation FROM rag_settings) WHERE value IS NOT NULL AND NOT EXISTS(SELECT 1 FROM rag_generations WHERE id=value)")?;
    for row in pointers.query_map([], |r| r.get::<_, String>(0))? {
        report.corrupt.push(format!("rag-generation:{}", row?));
    }
    let mut statement=connection.prepare("SELECT c.document_id,c.revision,c.chunk_id,c.payload,c.text_hash,r.content_hash FROM rag_chunks c JOIN document_revisions r ON r.document_id=c.document_id AND r.revision=c.revision ORDER BY c.document_id,c.revision,c.chunk_id")?;
    let mut rows = statement.query([])?;
    let mut previous = None;
    let mut source_readable = true;
    let mut expected = BTreeMap::new();
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let revision: i64 = row.get(1)?;
        let chunk_id: String = row.get(2)?;
        if previous.as_ref() != Some(&(id.clone(), revision)) {
            previous = Some((id.clone(), revision));
            source_readable = true;
            expected = match store.read_body(&id, &row.get::<_, String>(5)?) {
                Ok(body) => chunking::split(&body)
                    .into_iter()
                    .map(|chunk| (chunk.chunk_id.clone(), chunk))
                    .collect(),
                Err(Error::Integrity(_)) | Err(Error::Io(_)) => {
                    source_readable = false;
                    BTreeMap::new()
                }
                Err(error) => return Err(error),
            };
        }
        // The body audit reports the source error; derived data cannot be checked against it.
        if !source_readable {
            continue;
        }
        let payload: String = row.get(3)?;
        let text_hash: String = row.get(4)?;
        if expected.get(&chunk_id).is_none_or(|chunk| {
            serde_json::to_string(chunk).ok().as_ref() != Some(&payload)
                || hash(chunk.text.as_bytes()) != text_hash
        }) {
            report
                .corrupt
                .push(format!("rag-chunk:{id}@{revision}/{chunk_id}"));
        }
    }
    Ok(())
}
