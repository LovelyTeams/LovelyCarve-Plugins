//! The harness side of `run.blob` and `records.read`: uploaded blobs are
//! kept with the test run, and reads see the upstream records a test hands
//! the harness ([`super::Harness::upstream`]), as LovelyCarve would serve
//! them from the producers' published runs.

use std::collections::{BTreeMap, HashMap};

use rmpv::Value;

use super::{lock, FixtureHost, TestRecord};
use crate::{
    descriptor::kind_reads,
    protocol::{BlobAck, BlobPut, ReadItem, RecordsPage, RecordsRead, MAX_READ_PAGE},
    schema::{traits, RecordSchema, MAX_BLOB_BYTES, MAX_RUN_BLOB_BYTES},
    Error, Result,
};

/// Bytes a test run uploaded for `blob` fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TestBlob {
    pub mime: String,
    pub bytes: Vec<u8>,
}

#[derive(Default)]
pub(super) struct Blobs {
    next: u64,
    total: u64,
    /// id → (declared size, blob so far).
    values: HashMap<String, (u64, TestBlob)>,
}

impl Blobs {
    /// The complete blobs, by id.
    pub(super) fn complete(&self) -> BTreeMap<String, TestBlob> {
        self.values
            .iter()
            .filter(|(_, (size, blob))| blob.bytes.len() as u64 == *size)
            .map(|(id, (_, blob))| (id.clone(), blob.clone()))
            .collect()
    }

    pub(super) fn is_complete(&self, id: &str) -> bool {
        self.values
            .get(id)
            .is_some_and(|(size, blob)| blob.bytes.len() as u64 == *size)
    }
}

/// An upstream record and the schema of its type.
pub(super) struct UpstreamRecord {
    pub record: TestRecord,
    pub schema: RecordSchema,
}

impl FixtureHost {
    pub(super) fn put_blob(&self, put: BlobPut) -> Result<BlobAck> {
        let mut blobs = lock(&self.blobs);
        let Some(id) = put.blob_id else {
            let refused = if put.size > MAX_BLOB_BYTES {
                Some(format!(
                    "a {} byte {} value exceeds the {MAX_BLOB_BYTES} byte limit",
                    put.size, put.mime
                ))
            } else if blobs.total + put.size > MAX_RUN_BLOB_BYTES {
                Some(format!(
                    "the run's blobs would exceed {MAX_RUN_BLOB_BYTES} bytes"
                ))
            } else {
                None
            };
            if let Some(reason) = refused {
                lock(&self.output)
                    .warnings
                    .push(("blob_refused".to_owned(), reason.clone(), None));
                return Ok(BlobAck {
                    blob_id: None,
                    refused: Some(reason),
                });
            }
            if put.offset != 0 || put.data.0.len() as u64 > put.size {
                return Err(Error::invalid_params("the first chunk starts the value"));
            }
            blobs.next += 1;
            blobs.total += put.size;
            let id = format!("{}.b{}", put.run_id, blobs.next);
            blobs.values.insert(
                id.clone(),
                (
                    put.size,
                    TestBlob {
                        mime: put.mime,
                        bytes: put.data.0,
                    },
                ),
            );
            return Ok(BlobAck {
                blob_id: Some(id),
                refused: None,
            });
        };
        let (size, blob) = blobs
            .values
            .get_mut(&id)
            .ok_or_else(|| Error::invalid_params("unknown blob id"))?;
        if put.offset != blob.bytes.len() as u64 || put.offset + put.data.0.len() as u64 > *size {
            return Err(Error::invalid_params("blob chunks arrive in order"));
        }
        blob.bytes.extend_from_slice(&put.data.0);
        Ok(BlobAck {
            blob_id: Some(id),
            refused: None,
        })
    }

    /// One page of a declared read over the upstream records.
    pub(super) fn read_page(&self, request: RecordsRead) -> Result<RecordsPage> {
        let reads = lock(&self.reads);
        let read = reads
            .iter()
            .find(|read| read.source == request.source)
            .ok_or_else(|| {
                Error::new(
                    "UNDECLARED_READ",
                    format!("the analyzer does not read {}", request.source),
                )
            })?;
        let upstream = lock(&self.upstream);
        let start = request
            .cursor
            .as_deref()
            .map(str::parse::<usize>)
            .transpose()
            .map_err(|_| Error::invalid_params("invalid cursor"))?
            .unwrap_or(0);
        let limit = request.limit.clamp(1, MAX_READ_PAGE) as usize;
        let mut items = Vec::new();
        let mut next = None;
        for (index, upstream) in upstream.iter().enumerate().skip(start) {
            let roles = match read.trait_name() {
                Some(name) => match traits::roles(&upstream.schema, name) {
                    Some(roles) => roles,
                    None => continue,
                },
                None if upstream.record.record_type == read.source => read
                    .fields
                    .iter()
                    .map(|field| (field.id.clone(), field.id.clone()))
                    .collect(),
                None => continue,
            };
            let mut values = BTreeMap::new();
            for field in &read.fields {
                let stored = roles.get(&field.id).and_then(|id| {
                    upstream
                        .schema
                        .fields
                        .iter()
                        .find(|candidate| &candidate.id == id)
                });
                match stored {
                    Some(stored) if kind_reads(field.kind, stored.kind) => {}
                    Some(stored) => {
                        return Err(Error::new(
                            "READ_FIELD_MISMATCH",
                            format!(
                                "{}.{} is {}, read as {}",
                                upstream.schema.record_type,
                                stored.id,
                                stored.kind.as_str(),
                                field.kind.as_str()
                            ),
                        ));
                    }
                    None if read.trait_name().is_some() => {}
                    None => {
                        return Err(Error::new(
                            "READ_FIELD_MISMATCH",
                            format!("{} has no field {}", upstream.schema.record_type, field.id),
                        ));
                    }
                }
                let value = stored
                    .and_then(|stored| upstream.record.values.get(&stored.id))
                    .cloned()
                    .unwrap_or(Value::Nil);
                values.insert(field.id.clone(), value);
            }
            if !request
                .filters
                .iter()
                .all(|(field, value)| values.get(field) == Some(value))
            {
                continue;
            }
            if items.len() == limit {
                next = Some(index.to_string());
                break;
            }
            items.push(ReadItem {
                id: index.to_string(),
                run_id: "upstream".to_owned(),
                record_type: upstream.record.record_type.clone(),
                values,
                sources: upstream.record.sources.clone(),
            });
        }
        Ok(RecordsPage {
            items,
            cursor: next,
        })
    }
}
